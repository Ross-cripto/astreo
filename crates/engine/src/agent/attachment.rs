use std::{
	fs,
	io::{self, Read},
	path::{Path, PathBuf},
};

use agent_client_protocol_schema::v1::{
	ContentBlock, EmbeddedResource, EmbeddedResourceResource, ImageContent, ResourceLink,
	TextResourceContents,
};
use base64::{Engine as _, prelude::BASE64_STANDARD};

/// A file the person gives to the agent with a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
	path: PathBuf,
	content: Content,
}

#[derive(Clone, Debug, PartialEq)]
enum Content {
	Image {
		data: String,
		kind: &'static str,
	},
	Text(String),
	/// The agent can open it by itself.
	InProject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentError {
	Unreadable(io::ErrorKind),
	TooLarge,
	/// It is outside the project, where the agent cannot open it, and it is neither text nor an image.
	OutOfReach,
}

/// What the companies take in one image.
const LARGEST_IMAGE: u64 = 5 * 1024 * 1024;
/// More text than this would fill what the model can keep in mind.
const LARGEST_TEXT: u64 = 256 * 1024;

impl Attachment {
	/// Reads the file, so never on the engine's thread. What is pasted has to be saved first.
	pub fn read(path: &Path, project: &Path) -> Result<Self, AttachmentError> {
		let path = path.canonicalize()?;
		let about = fs::metadata(&path)?;
		if !about.is_file() {
			return Err(AttachmentError::Unreadable(io::ErrorKind::InvalidInput));
		}
		let mut file = fs::File::open(&path)?;
		let mut start = [0; 12];
		let read = file.read(&mut start)?;
		let content = if let Some(kind) = image(&start[..read]) {
			if about.len() > LARGEST_IMAGE {
				return Err(AttachmentError::TooLarge);
			}
			Content::Image {
				data: BASE64_STANDARD.encode(fs::read(&path)?),
				kind,
			}
		} else if project
			.canonicalize()
			.is_ok_and(|project| path.starts_with(project))
		{
			Content::InProject
		} else if about.len() > LARGEST_TEXT {
			return Err(AttachmentError::TooLarge);
		} else {
			let text = String::from_utf8(fs::read(&path)?);
			Content::Text(text.map_err(|_| AttachmentError::OutOfReach)?)
		};
		Ok(Self { path, content })
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	pub(super) fn block(&self) -> ContentBlock {
		let uri = uri(&self.path);
		match &self.content {
			Content::Image { data, kind } => {
				ContentBlock::Image(ImageContent::new(data.clone(), *kind).uri(uri))
			}
			Content::Text(text) => {
				let text = TextResourceContents::new(text.clone(), uri);
				let text = EmbeddedResourceResource::TextResourceContents(text);
				ContentBlock::Resource(EmbeddedResource::new(text))
			}
			Content::InProject => {
				let name = self.path.file_name().unwrap_or_default().to_string_lossy();
				ContentBlock::ResourceLink(ResourceLink::new(name, uri))
			}
		}
	}
}

/// By what it is, not by its name: a screenshot saved with another extension is refused by the API.
fn image(start: &[u8]) -> Option<&'static str> {
	match start {
		[0x89, b'P', b'N', b'G', ..] => Some("image/png"),
		[0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
		[b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
		[
			b'R',
			b'I',
			b'F',
			b'F',
			_,
			_,
			_,
			_,
			b'W',
			b'E',
			b'B',
			b'P',
			..,
		] => Some("image/webp"),
		_ => None,
	}
}

fn uri(path: &Path) -> String {
	use std::{fmt::Write, os::unix::ffi::OsStrExt};

	let mut uri = String::from("file://");
	for byte in path.as_os_str().as_bytes() {
		match byte {
			b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
				uri.push(char::from(*byte));
			}
			_ => _ = write!(uri, "%{byte:02X}"),
		}
	}
	uri
}

impl From<io::Error> for AttachmentError {
	fn from(error: io::Error) -> Self {
		Self::Unreadable(error.kind())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn each_file_goes_the_way_the_agent_can_read_it() {
		let folder = tempfile::tempdir().unwrap();
		let project = folder.path().join("my project");
		fs::create_dir(&project).unwrap();
		let file = |path: PathBuf, content: &[u8]| {
			fs::write(&path, content).unwrap();
			Attachment::read(&path, &project)
		};

		let inside = file(project.join("a b.pdf"), b"%PDF\xff").unwrap();
		let ContentBlock::ResourceLink(link) = inside.block() else {
			panic!("not a link")
		};
		assert!(link.uri.starts_with("file:///") && link.uri.ends_with("/my%20project/a%20b.pdf"));

		let notes = file(folder.path().join("notes.txt"), b"buy milk").unwrap();
		assert!(matches!(notes.block(), ContentBlock::Resource(_)));

		let photo = file(folder.path().join("photo.txt"), b"\x89PNG\r\n\x1a\n....").unwrap();
		let ContentBlock::Image(photo) = photo.block() else {
			panic!("not an image")
		};
		assert_eq!(photo.mime_type, "image/png");

		let outside = file(folder.path().join("book.pdf"), b"%PDF\xff\xfe");
		assert_eq!(outside, Err(AttachmentError::OutOfReach));
		let long = vec![b'a'; LARGEST_TEXT as usize + 1];
		assert_eq!(
			file(folder.path().join("long.txt"), &long),
			Err(AttachmentError::TooLarge)
		);
		let missing = Attachment::read(&project.join("nothing"), &project);
		assert_eq!(
			missing,
			Err(AttachmentError::Unreadable(io::ErrorKind::NotFound))
		);
	}
}
