use std::{
	fs,
	path::{Component, Path, PathBuf},
	sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
	Error,
	cli::{checked_revision, git},
};
use crate::untrusted;

/// A larger file is not read: nobody would, and its lines would fill the memory.
pub const MOST_BYTES: u64 = 8 * 1024 * 1024;
/// A photo is larger than any text, and it is one thing to keep.
const MOST_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// What a file has, to be read and never edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
	Text {
		text: Arc<str>,
		encoding: Encoding,
	},
	/// A picture that can be shown. Nobody has looked yet whether it is whole.
	Image {
		bytes: Arc<[u8]>,
	},
	Binary {
		size: u64,
	},
	TooBig {
		size: u64,
	},
	/// A link, which is never followed: it could lead out of the project.
	Link {
		target: String,
	},
	/// Another repository inside this one.
	Submodule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoding {
	#[default]
	Utf8,
	Utf16,
	/// Not Unicode: each byte is read as its Latin-1 letter.
	Latin1,
}

/// A file of the project as it is in `folder` now, or as `revision` has it.
pub fn read_file(folder: &Path, revision: Option<&str>, path: &str) -> Result<Content, Error> {
	checked_path(path)?;
	match revision {
		Some(revision) => read_committed(folder, checked_revision(revision)?, path),
		None => read_present(folder, path),
	}
}

/// A path from the project's folder that stays in it and out of git's own files.
pub(super) fn checked_path(path: &str) -> Result<(), Error> {
	let inside = !path.is_empty()
		&& !path.contains('\0')
		&& Path::new(path).components().all(|part| match part {
			Component::Normal(name) => !name.eq_ignore_ascii_case(".git"),
			_ => false,
		});
	if inside { Ok(()) } else { Err(Error::Outside) }
}

fn read_present(folder: &Path, path: &str) -> Result<Content, Error> {
	let missing = |_| Error::NotFound;
	let root = folder.canonicalize().map_err(missing)?;
	let full: PathBuf = root.join(path);
	let parent = full.parent().ok_or(Error::Outside)?;
	// A folder on the way can be a link that leads somewhere else.
	let parent = parent.canonicalize().map_err(missing)?;
	let inside = parent.strip_prefix(&root).map_err(|_| Error::Outside)?;
	let about = fs::symlink_metadata(&full).map_err(missing)?;
	if about.is_symlink() {
		let target = fs::read_link(&full).map_err(missing)?;
		return Ok(Content::Link {
			target: target.to_string_lossy().into_owned(),
		});
	}
	if about.is_dir() {
		return Ok(Content::Submodule);
	}
	// Opening a pipe or a device could wait for ever.
	if !about.is_file() {
		return Err(Error::NotFound);
	}
	let most = most_bytes(path);
	if about.len() > most {
		return Ok(Content::TooBig { size: about.len() });
	}
	let name = full.file_name().ok_or(Error::Outside)?;
	let bytes = untrusted::read(&root, inside.join(name), most)
		.map_err(|error| Error::Failed(error.to_string()))?;
	Ok(decode(bytes))
}

fn read_committed(folder: &Path, revision: &str, path: &str) -> Result<Content, Error> {
	let listed = git(
		folder,
		&[
			"--literal-pathspecs",
			"ls-tree",
			"-z",
			"-l",
			"--end-of-options",
			revision,
			"--",
			path,
		],
	)?;
	let listed = String::from_utf8_lossy(&listed);
	let entry = listed.split('\t').next().unwrap_or_default();
	let mut fields = entry.split_ascii_whitespace();
	let (Some(mode), Some(_kind), Some(id), Some(size)) =
		(fields.next(), fields.next(), fields.next(), fields.next())
	else {
		return Err(Error::NotFound);
	};
	if mode == "160000" {
		return Ok(Content::Submodule);
	}
	let size: u64 = size.parse().map_err(|_| Error::NotFound)?;
	if size > most_bytes(path) {
		return Ok(Content::TooBig { size });
	}
	let bytes = git(folder, &["cat-file", "blob", id])?;
	if mode == "120000" {
		return Ok(Content::Link {
			target: String::from_utf8_lossy(&bytes).into_owned(),
		});
	}
	Ok(decode(bytes))
}

fn most_bytes(path: &str) -> u64 {
	let end = path.rsplit_once('.').map(|(_, end)| end.to_lowercase());
	let is_image = end.is_some_and(|end| IMAGE_ENDS.contains(&end.as_str()));
	if is_image {
		MOST_IMAGE_BYTES
	} else {
		MOST_BYTES
	}
}

const IMAGE_ENDS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tiff"];

/// By how it starts, whatever its name says.
fn is_image(bytes: &[u8]) -> bool {
	let starts: [&[u8]; 8] = [
		b"\x89PNG\r\n\x1a\n",
		b"\xff\xd8\xff",
		b"GIF87a",
		b"GIF89a",
		b"\0\0\x01\0",
		b"II*\0",
		b"MM\0*",
		b"BM",
	];
	let is_webp = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP");
	is_webp || bytes.contains(&0) && starts.iter().any(|start| bytes.starts_with(start))
}

fn decode(bytes: Vec<u8>) -> Content {
	let size = bytes.len() as u64;
	if is_image(&bytes) {
		return Content::Image {
			bytes: bytes.into(),
		};
	}
	if size > MOST_BYTES {
		return Content::TooBig { size };
	}
	let text = |text: String, encoding| Content::Text {
		text: text.into(),
		encoding,
	};
	let utf16 = |from_bytes: fn([u8; 2]) -> u16| {
		let units: Vec<u16> = bytes[2..]
			.as_chunks::<2>()
			.0
			.iter()
			.map(|pair| from_bytes(*pair))
			.collect();
		String::from_utf16_lossy(&units)
	};
	match *bytes.as_slice() {
		[0xff, 0xfe, ..] => return text(utf16(u16::from_le_bytes), Encoding::Utf16),
		[0xfe, 0xff, ..] => return text(utf16(u16::from_be_bytes), Encoding::Utf16),
		_ => {}
	}
	// The same test git makes.
	if bytes.iter().take(8000).any(|byte| *byte == 0) {
		return Content::Binary { size };
	}
	let bytes = match bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
		Some(rest) => rest.to_vec(),
		None => bytes,
	};
	match String::from_utf8(bytes) {
		Ok(found) => text(found, Encoding::Utf8),
		Err(error) => text(
			error
				.as_bytes()
				.iter()
				.map(|byte| char::from(*byte))
				.collect(),
			Encoding::Latin1,
		),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	fn text(text: &str, encoding: Encoding) -> Content {
		Content::Text {
			text: text.into(),
			encoding,
		}
	}

	#[test]
	fn each_kind_of_file_is_told_apart() {
		let project = Folder::repository();
		project.write("plain", "año\n");
		project.write("bom", [0xef, 0xbb, 0xbf, b'a']);
		project.write("wide", [0xff, 0xfe, b'a', 0]);
		project.write("latin", [b'a', 0xf1]);
		project.write("picture", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
		project.write("image", [0x89, b'P', 0, 1]);
		project.write("huge", vec![b'a'; MOST_BYTES as usize + 1]);
		std::os::unix::fs::symlink("/etc/hosts", project.path().join("link")).unwrap();
		project.commit("one");
		for revision in [None, Some("HEAD")] {
			let read = |path| read_file(project.path(), revision, path).unwrap();
			assert_eq!(read("plain"), text("año\n", Encoding::Utf8));
			assert_eq!(read("bom"), text("a", Encoding::Utf8));
			assert_eq!(read("wide"), text("a", Encoding::Utf16));
			assert_eq!(read("latin"), text("añ", Encoding::Latin1));
			assert!(matches!(read("picture"), Content::Image { bytes } if bytes.len() == 16));
			assert_eq!(read("image"), Content::Binary { size: 4 });
			assert_eq!(
				read("huge"),
				Content::TooBig {
					size: MOST_BYTES + 1
				}
			);
			assert_eq!(
				read("link"),
				Content::Link {
					target: "/etc/hosts".into()
				}
			);
		}
	}

	#[test]
	fn nothing_outside_the_project_is_read() {
		let project = Folder::repository();
		let other = Folder::new();
		other.write("secret", "x");
		std::os::unix::fs::symlink(other.path(), project.path().join("out")).unwrap();
		for path in [
			"../x",
			"/etc/hosts",
			".git/config",
			"a/../../x",
			"out/secret",
		] {
			assert_eq!(
				read_file(project.path(), None, path),
				Err(Error::Outside),
				"{path}"
			);
		}
	}
}
