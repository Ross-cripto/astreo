//! Files in folders where the task of an agent writes: its copy, its home and what git keeps of it.
//!
//! Whatever is there can be a link to a file of the person, a pipe that never ends, or change between
//! two looks. So nothing there is opened or written by its path alone.

use std::{
	fs::{self, File},
	io::{self, ErrorKind, Read, Write},
	path::{Component, Path},
	sync::atomic::{AtomicU64, Ordering},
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

/// Leaves a file with these bytes, whatever was there: who reads it finds it whole, and a link in its
/// place is taken away and not followed.
pub(crate) fn put(place: &Path, bytes: &[u8]) -> io::Result<()> {
	static TIMES: AtomicU64 = AtomicU64::new(0);
	let time = TIMES.fetch_add(1, Ordering::Relaxed);
	let mut fresh = place.as_os_str().to_owned();
	fresh.push(format!(".{}.{time}", std::process::id()));
	_ = fs::remove_file(&fresh);
	File::create_new(&fresh)
		.and_then(|mut file| file.write_all(bytes))
		.and_then(|()| fs::rename(&fresh, place))
		.inspect_err(|_| _ = fs::remove_file(&fresh))
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;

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

		put(&root.join("link"), b"new").unwrap();
		assert_eq!(read(&root, "link", 100).unwrap(), b"new");
		assert_eq!(
			fs::read(home.path().join("out/private")).unwrap(),
			b"private"
		);
		assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
	}
}
