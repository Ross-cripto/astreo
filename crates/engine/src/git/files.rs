//! What a file of a copy has, and which files changed.

use std::{
	collections::BTreeMap,
	ffi::{OsStr, OsString},
	fs,
	io::{self, ErrorKind, Read},
	os::unix::ffi::{OsStrExt, OsStringExt},
	path::{Component, Path},
	thread,
};

use super::{
	GitError,
	run::{Git, Object, Stamp},
};
use crate::{Unshown, untrusted};

/// Above this nobody reads a file, and its rows would fill the memory.
pub(super) const LARGEST: u64 = 4 * 1024 * 1024;
const MOST_LINES: usize = 100_000;
/// Where git looks for a zero to tell a file is not text.
const FIRST_BYTES: usize = 8000;

const KIND: u32 = 0o170000;
const FILE: u32 = 0o100000;
const FOLDER: u32 = 0o040000;
const LINK: u32 = 0o120000;

/// A path in a copy, as git and the disk have it. It can be no text at all.
pub(super) type Name = OsString;

pub(super) enum Content {
	Text(String),
	Binary(Vec<u8>),
	Other(Unshown),
}

impl Content {
	pub(super) fn of(bytes: Vec<u8>) -> Self {
		let first = &bytes[..bytes.len().min(FIRST_BYTES)];
		if first.contains(&0) {
			return Self::Binary(bytes);
		}
		if bytes.iter().filter(|byte| **byte == b'\n').count() > MOST_LINES {
			return Self::Other(Unshown::TooLarge);
		}
		Self::Text(match String::from_utf8(bytes) {
			Ok(text) => text,
			Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
		})
	}

	pub(super) fn unshown(&self) -> Option<Unshown> {
		match self {
			Self::Text(_) => None,
			Self::Binary(_) => Some(Unshown::Binary),
			Self::Other(why) => Some(*why),
		}
	}
}

impl From<Object> for Content {
	fn from(object: Object) -> Self {
		match object {
			Object::Bytes(bytes) => Self::of(bytes),
			Object::TooLarge => Self::Other(Unshown::TooLarge),
			// The commit of a repository inside this one is not an object of this one.
			Object::Missing => Self::Other(Unshown::Repository),
		}
	}
}

/// What a name has in the folder of a copy. None when it has nothing, or a thing git does not keep.
pub(super) fn read(root: &Path, name: &OsStr) -> Option<Content> {
	let kind = look(root, name)?.mode & KIND;
	let path = root.join(name);
	if kind == FOLDER {
		let is_repository = path.join(".git").exists();
		return is_repository.then_some(Content::Other(Unshown::Repository));
	}
	match read_bytes(root, name, kind == LINK) {
		Ok(bytes) if bytes.len() as u64 > LARGEST => Some(Content::Other(Unshown::TooLarge)),
		Ok(bytes) => Some(Content::of(bytes)),
		Err(error) if error.kind() == ErrorKind::NotFound => None,
		Err(_) => Some(Content::Other(Unshown::Closed)),
	}
}

fn read_bytes(root: &Path, name: &OsStr, is_link: bool) -> io::Result<Vec<u8>> {
	if is_link {
		// Its text is where it leads. It is never followed: that can be out of the copy.
		return Ok(fs::read_link(root.join(name))?.into_os_string().into_vec());
	}
	let mut bytes = Vec::new();
	untrusted::open(root, name)?
		.take(LARGEST + 1)
		.read_to_end(&mut bytes)?;
	Ok(bytes)
}

/// The state of a name in a copy, without reading it. A file behind a link to a folder is not in the
/// copy, and what is not a file, a link or a folder would leave who opens it waiting.
pub(super) fn look(root: &Path, name: &OsStr) -> Option<Stamp> {
	let mut place = root.to_owned();
	let mut stamp = None;
	for part in Path::new(name).components() {
		let Component::Normal(part) = part else {
			return None;
		};
		if stamp.is_some_and(|stamp: Stamp| stamp.mode & KIND != FOLDER) {
			return None;
		}
		place.push(part);
		stamp = Some(Stamp::read(&place)?);
	}
	stamp.filter(|stamp| matches!(stamp.mode & KIND, FILE | FOLDER | LINK))
}

/// The files that are not as they were in a commit, and the object each one was. Those that were not
/// there have none.
pub(super) type Different = BTreeMap<Name, Option<String>>;

/// Asks git for the files that changed since a commit, in all the copy or only in some names.
pub(super) fn different(git: &Git, base: &str, names: &[Name]) -> Result<Different, GitError> {
	let changed = || {
		let mut command = git.command([
			"diff",
			"--raw",
			"-z",
			"--no-abbrev",
			"--no-renames",
			"--no-ext-diff",
			"--no-textconv",
			"--no-relative",
			"--no-color",
			base,
			"--",
		])?;
		command.args(names);
		git.finish(command, &[])
	};
	let new = || {
		let mut command = git.command([
			"ls-files",
			"--others",
			"--exclude-standard",
			"--full-name",
			"-z",
			"--",
		])?;
		command.args(names);
		git.finish(command, &[])
	};
	let (changed, new) = thread::scope(|scope| {
		let new = scope.spawn(new);
		let changed = changed();
		let new = new.join().unwrap_or(Err(GitError::Gone));
		(changed, new)
	});
	let mut different = parse(&changed?);
	for name in new?
		.split(|byte| *byte == 0)
		.filter(|name| !name.is_empty())
	{
		// A repository ends with `/`.
		let name = name.strip_suffix(b"/").unwrap_or(name);
		different
			.entry(OsStr::from_bytes(name).to_owned())
			.or_default();
	}
	Ok(different)
}

/// `:<mode> <mode> <object> <object> <status>`, a zero, the name and another zero, for each file.
fn parse(said: &[u8]) -> Different {
	let mut words = said.split(|byte| *byte == 0);
	let mut different = Different::new();
	while let (Some(about), Some(name)) = (words.next(), words.next()) {
		let about = String::from_utf8_lossy(about);
		let mut parts = about.trim_start_matches(':').split(' ');
		let was_there = parts.next().is_some_and(|mode| mode != "000000");
		let object = parts.nth(1).unwrap_or_default();
		// A file with conflicts comes twice, and one of them says nothing of what it was.
		let old = was_there.then(|| object.to_owned());
		let known = different
			.entry(OsStr::from_bytes(name).to_owned())
			.or_default();
		*known = old.or(known.take());
	}
	different
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;

	#[test]
	fn only_what_is_in_the_copy_is_read() {
		let home = tempfile::tempdir().unwrap();
		let root = home.path().join("copy");
		fs::create_dir_all(root.join("a/b")).unwrap();
		fs::write(home.path().join("secret"), "secret").unwrap();
		fs::write(root.join("a/b/c"), "text").unwrap();
		fs::write(root.join("zero"), "a\0b").unwrap();
		symlink("../secret", root.join("file")).unwrap();
		symlink("..", root.join("folder")).unwrap();
		let has = |name: &str| match read(&root, OsStr::new(name)) {
			Some(Content::Text(text)) => text,
			Some(Content::Binary(_)) => "binary".to_owned(),
			Some(Content::Other(_)) => "other".to_owned(),
			None => "nothing".to_owned(),
		};
		assert_eq!(has("a/b/c"), "text");
		assert_eq!(has("zero"), "binary");
		assert_eq!(has("file"), "../secret");
		assert_eq!(has("folder"), "..");
		for name in [
			"folder/secret",
			"../secret",
			"a/b",
			"no",
			"a/b/c/d",
			"/etc/hosts",
		] {
			assert_eq!(has(name), "nothing", "{name}");
		}
	}
}
