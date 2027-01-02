//! A repository for a copy that nothing may lead from to the one it was made of.

use std::{
	fs,
	io::{self, ErrorKind},
	os::unix::ffi::OsStrExt,
	path::{Path, PathBuf},
};

use super::GitError;
use crate::project::{self, cli::git};

/// Makes `copy` a repository of its own, at the commit where `folder` is. What is done in it can't
/// change the other one: it reads the objects where they are, and writes its own apart.
///
/// The files are for who asks for it, and until then git sees all of them as taken out. It gives the
/// folder of the objects, which has to be at hand of who uses the copy, and the commit.
pub(crate) fn alone(folder: &Path, copy: &Path) -> Result<(PathBuf, String), GitError> {
	let asked = |arguments: &[&str]| {
		let said = git(folder, arguments)?;
		Ok::<_, project::Error>(String::from_utf8_lossy(&said).trim().to_owned())
	};
	let objects = asked(&["rev-parse", "--git-path", "objects"])
		.ok()
		.and_then(|objects| folder.join(objects).canonicalize().ok())
		.ok_or(GitError::NotARepository)?;
	let commit = asked(&["rev-parse", "--verify", "HEAD^{commit}"]).or(Err(GitError::NoCommits))?;
	let made = || -> io::Result<()> {
		let said = |error: project::Error| io::Error::other(format!("{error:?}"));
		fs::create_dir_all(copy)?;
		git(copy, &["init", "--quiet", "--template="]).map_err(said)?;
		let own = copy.join(".git");
		fs::create_dir_all(own.join("objects/info"))?;
		let mut lines = objects.as_os_str().as_bytes().to_vec();
		lines.push(b'\n');
		fs::write(own.join("objects/info/alternates"), lines)?;
		let Some(shared) = objects.parent() else {
			return Ok(());
		};
		// Where the history that was brought begins, when it was not all of it, and what the person does
		// not want to see as new.
		fs::create_dir_all(own.join("info"))?;
		for known in ["shallow", "info/exclude"] {
			match fs::copy(shared.join(known), own.join(known)) {
				Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
				_ => {}
			}
		}
		Ok(())
	};
	made().map_err(|error| GitError::Failed(error.to_string()))?;
	Ok((objects, commit))
}
