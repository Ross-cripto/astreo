//! What is pasted or dropped on a message: a copy in Astreo's folder, so it is still there when the
//! message is read again.

use std::{
	fs, io,
	os::unix::fs::{DirBuilderExt, OpenOptionsExt},
	path::{Path, PathBuf},
	sync::Arc,
	time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use super::Brought;

/// What the person pasted or dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dropped {
	File(PathBuf),
	/// Something that is in no file of this computer, as a picture, and how to call it.
	Picture {
		name: String,
		bytes: Arc<[u8]>,
	},
}

/// Why something could not be brought into a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyFailure {
	NotFound {
		path: PathBuf,
	},
	/// A folder out of the project, or something that is not a file.
	NotAFile {
		path: PathBuf,
	},
	TooBig {
		path: PathBuf,
	},
	/// It could not be read, or its copy written. `detail` is what the system said.
	Failed {
		detail: String,
	},
}

/// More than this is for a disk and not for a message.
pub(crate) const BIGGEST: u64 = 100 * 1024 * 1024;

/// A file as it travels to the computer that has the projects, where there is that room for it.
pub(crate) fn read_whole(path: &Path, room: u64) -> Result<Dropped, CopyFailure> {
	let path = path.to_path_buf();
	let Ok(about) = fs::metadata(&path) else {
		return Err(CopyFailure::NotFound { path });
	};
	if !about.is_file() {
		return Err(CopyFailure::NotAFile { path });
	}
	if about.len() > room {
		return Err(CopyFailure::TooBig { path });
	}
	let name = path.file_name().unwrap_or_default().to_string_lossy();
	Ok(Dropped::Picture {
		name: name.into_owned(),
		bytes: fs::read(&path)?.into(),
	})
}

/// A file that is in the project is named where it is. Any other is copied into a folder of its own
/// in `copies`, so two with the same name don't meet.
pub(crate) fn bring(
	what: &Dropped,
	project: Option<&Path>,
	copies: &Path,
) -> Result<Brought, CopyFailure> {
	match what {
		Dropped::Picture { name, bytes } => {
			let path = place(copies, name)?;
			let mut file = fs::OpenOptions::new()
				.write(true)
				.create_new(true)
				.mode(0o600)
				.open(&path)?;
			io::Write::write_all(&mut file, bytes)?;
			Ok(Brought::Copy {
				path,
				name: name.clone(),
			})
		}
		Dropped::File(path) => {
			let missing = |_| CopyFailure::NotFound { path: path.clone() };
			let real = path.canonicalize().map_err(missing)?;
			let about = fs::metadata(&real).map_err(missing)?;
			let inside = project
				.and_then(|project| project.canonicalize().ok())
				.and_then(|root| real.strip_prefix(root).ok()?.to_str().map(str::to_owned))
				.filter(|path| !path.is_empty() && !path.split('/').any(|part| part == ".git"));
			if let Some(path) = inside {
				return Ok(Brought::File { path });
			}
			if !about.is_file() {
				return Err(CopyFailure::NotAFile { path: path.clone() });
			}
			if about.len() > BIGGEST {
				return Err(CopyFailure::TooBig { path: path.clone() });
			}
			let name = path
				.file_name()
				.or(real.file_name())
				.unwrap_or_default()
				.to_string_lossy()
				.into_owned();
			let copy = place(copies, &name)?;
			fs::copy(&real, &copy)?;
			Ok(Brought::Copy { path: copy, name })
		}
	}
}

/// Where a new copy goes.
fn place(copies: &Path, name: &str) -> Result<PathBuf, CopyFailure> {
	let mut builder = fs::DirBuilder::new();
	builder.mode(0o700);
	builder.recursive(true).create(copies)?;
	builder.recursive(false);
	let mut number = SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.map_or(0, |since| since.as_micros());
	loop {
		let folder = copies.join(format!("{number:x}"));
		match builder.create(&folder) {
			Ok(()) => {
				// The name can come from another program, and it is only a name.
				let name = Path::new(name).file_name().unwrap_or("file".as_ref());
				return Ok(folder.join(name));
			}
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
			Err(error) => return Err(error.into()),
		}
	}
}

impl From<io::Error> for CopyFailure {
	fn from(error: io::Error) -> Self {
		Self::Failed {
			detail: error.to_string(),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	#[test]
	fn what_is_out_of_the_project_is_copied_and_what_is_in_it_is_named() {
		let (project, other, copies) = (Folder::new(), Folder::new(), Folder::new());
		project.write("src/a.rs", "x");
		other.write("photo.png", "one");
		let copies = copies.path().join("brought");
		let file = |path: PathBuf| bring(&Dropped::File(path), Some(project.path()), &copies);

		assert_eq!(
			file(project.path().join("src/../src/a.rs")),
			Ok(Brought::File {
				path: "src/a.rs".into()
			})
		);

		let copied = |path| match file(path) {
			Ok(Brought::Copy { path, name }) => (path, name),
			other => panic!("not a copy: {other:?}"),
		};
		let (first, name) = copied(other.path().join("photo.png"));
		other.write("photo.png", "two");
		let (second, _) = copied(other.path().join("photo.png"));
		assert_eq!(name, "photo.png");
		assert_eq!(fs::read_to_string(first).unwrap(), "one");
		assert_eq!(fs::read_to_string(second).unwrap(), "two");

		// A link in the project that leads out of it is a copy of what it leads to.
		let link = project.path().join("link.png");
		std::os::unix::fs::symlink(other.path().join("photo.png"), &link).unwrap();
		assert!(copied(link).0.starts_with(&copies));

		let folder = other.path().to_owned();
		assert_eq!(
			file(folder.clone()),
			Err(CopyFailure::NotAFile { path: folder })
		);
	}

	#[test]
	fn the_name_of_a_picture_never_leaves_its_folder() {
		let copies = Folder::new();
		let picture = Dropped::Picture {
			name: "../../out.png".into(),
			bytes: Arc::from(*b"png"),
		};
		let Ok(Brought::Copy { path, .. }) = bring(&picture, None, copies.path()) else {
			panic!("not a copy");
		};
		assert_eq!(path.parent().unwrap().parent(), Some(copies.path()));
		assert_eq!(fs::read(path).unwrap(), b"png");
	}
}
