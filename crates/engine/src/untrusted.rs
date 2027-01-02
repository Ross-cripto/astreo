//! Files in folders where the task of an agent writes: its copy, its home and what git keeps of it.
//!
//! Whatever is there can be a link to a file of the person, a pipe that never ends, or change between
//! two looks. So nothing there is opened or written by its path alone.

use std::{
	fs::File,
	io::{self, ErrorKind, Read},
	path::{Component, Path},
};

use rustix::fs::{Mode, OFlags, openat};

/// Opens a plain file to read it. `path` goes from `root`, and no part of it can be a link.
pub(crate) fn open(root: &Path, path: impl AsRef<Path>) -> io::Result<File> {
	let mut parts = path.as_ref().components().peekable();
	let mut place = File::open(root)?;
	while let Some(part) = parts.next() {
		let Component::Normal(part) = part else {
			return Err(ErrorKind::InvalidInput.into());
		};
		let kind = match parts.peek() {
			Some(_) => OFlags::DIRECTORY,
			// Opening a pipe would wait for who writes in it.
			None => OFlags::NONBLOCK,
		};
		let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | kind;
		place = openat(&place, part, flags, Mode::empty())?.into();
	}
	if place.metadata()?.is_file() {
		Ok(place)
	} else {
		Err(ErrorKind::InvalidInput.into())
	}
}

/// What such a file has, if it is not of more than `most` bytes.
pub(crate) fn read(root: &Path, path: impl AsRef<Path>, most: u64) -> io::Result<Vec<u8>> {
	let mut bytes = Vec::new();
	open(root, path)?.take(most + 1).read_to_end(&mut bytes)?;
	if bytes.len() as u64 > most {
		return Err(ErrorKind::FileTooLarge.into());
	}
	Ok(bytes)
}

#[cfg(test)]
mod tests {
	use std::{fs, os::unix::fs::symlink};

	use super::*;
	use crate::{Readers, replace};

	#[test]
	fn no_link_is_followed_nor_a_pipe_waited_for() {
		let home = tempfile::tempdir().unwrap();
		let root = home.path().join("root");
		fs::create_dir_all(root.join("a")).unwrap();
		fs::create_dir(home.path().join("out")).unwrap();
		fs::write(home.path().join("out/private"), "private").unwrap();
		fs::write(root.join("a/plain"), "plain").unwrap();
		symlink(home.path().join("out/private"), root.join("link")).unwrap();
		symlink(home.path().join("out"), root.join("folder")).unwrap();
		let pipe = std::process::Command::new("mkfifo")
			.arg(root.join("pipe"))
			.status();
		assert!(pipe.unwrap().success());

		assert_eq!(read(&root, "a/plain", 5).unwrap(), b"plain");
		assert!(read(&root, "a/plain", 4).is_err());
		for path in [
			"link",
			"folder/private",
			"pipe",
			"a",
			"",
			"../out/private",
			"/etc/hosts",
		] {
			assert!(read(&root, path, 100).is_err(), "{path}");
		}

		replace(&root.join("link"), b"new", Readers::Shared).unwrap();
		assert_eq!(read(&root, "link", 100).unwrap(), b"new");
		assert_eq!(
			fs::read(home.path().join("out/private")).unwrap(),
			b"private"
		);
		assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
	}
}
