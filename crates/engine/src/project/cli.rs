//! Runs the programs this part and `forge` need, and reads the little of git they need.

use std::{ffi::OsStr, io, path::Path, time::Duration};

use super::Error;
use crate::{GitError, computer::run, git::run::Git};

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Names and texts as they are, whatever the person likes to see in a terminal.
const PLAIN: [&str; 4] = ["-c", "core.quotePath=false", "-c", "color.ui=false"];

/// What `git` says in `folder`. Nothing that a repository or a person configured is run: what is
/// asked here only reads, and the folder can be anyone's.
pub(crate) fn git<S: AsRef<OsStr>>(folder: &Path, args: &[S]) -> Result<Vec<u8>, Error> {
	git_told(folder, args, None)
}

/// The same, for what `git` reads from its input.
pub(crate) fn git_told<S: AsRef<OsStr>>(
	folder: &Path,
	args: &[S],
	input: Option<Vec<u8>>,
) -> Result<Vec<u8>, Error> {
	if !folder.is_dir() {
		return Err(Error::NotFound);
	}
	let mut command = Git::reading(folder).command(PLAIN)?;
	command.args(args);
	let output = run(&mut command, input, GIT_TIMEOUT)?;
	let said = String::from_utf8_lossy(&output.stderr);
	if output.status.success() {
		Ok(output.stdout)
	} else if said.contains("not a git repository") {
		Err(Error::NotARepository)
	} else {
		Err(Error::Failed(said.trim().to_owned()))
	}
}

/// How a program that [`run`] could not see to its end failed, when it is `git`.
impl From<io::Error> for Error {
	fn from(error: io::Error) -> Self {
		match error.kind() {
			io::ErrorKind::NotFound => Self::NoGit,
			io::ErrorKind::TimedOut => Self::TimedOut,
			_ => Self::Failed(error.to_string()),
		}
	}
}

impl From<GitError> for Error {
	fn from(error: GitError) -> Self {
		match error {
			GitError::NoGit => Self::NoGit,
			GitError::NotARepository => Self::NotARepository,
			GitError::NotOwned => Self::NotOwned,
			GitError::Gone => Self::NotFound,
			GitError::Failed(detail) => Self::Failed(detail),
			other => Self::Failed(format!("{other:?}")),
		}
	}
}

/// A revision is given to git as one, never as an option.
pub(crate) fn checked_revision(revision: &str) -> Result<&str, Error> {
	if revision.is_empty() || revision.starts_with('-') || revision.contains(['\0', ':']) {
		Err(Error::NotFound)
	} else {
		Ok(revision)
	}
}
