//! The copies of a project where tasks work, and what each one changed.
//!
//! [`Repository`] is the only way in. All that changes something, and the list of what changed, is
//! asked to the `git` program (`run.rs`); the lines are compared here, because both texts are needed
//! whole for their colours.

mod alone;
mod apart;
mod begin;
mod commit;
pub(crate) mod compare;
mod copies;
mod files;
mod first;
mod leaving;
mod live;
mod reader;
mod renames;
pub(crate) mod run;
mod snapshots;
mod words;

use std::{io, path::Path};

use serde::{Deserialize, Serialize};

pub(crate) use alone::alone;
pub(crate) use begin::begin;
pub use commit::BranchState;
pub use copies::{Repository, Start, WorkCopy};
pub(crate) use leaving::Leaving;
pub use leaving::Unsaid;
pub use live::Watching;
pub use reader::Ticks;
pub(crate) use words::pairs as alike;

/// Why something about a project's Git could not be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitError {
	/// There is no `git` in this computer.
	NoGit,
	NotARepository,
	/// The repository has no commit yet, so there is nothing to make a copy of.
	NoCommits,
	/// The repository belongs to another user of the computer, and git does not trust it.
	NotOwned,
	/// The folder, the branch or the commit is not there any more.
	Gone,
	/// The copy has work that is nowhere else: files without a commit, and commits no other branch has.
	OnlyHere {
		files: usize,
		commits: usize,
	},
	/// Another git is working in it. It can be tried again.
	Busy,
	/// The copy is not on the branch of its task, so what it has is not of it.
	OtherBranch,
	/// A merge left files with both versions in them, and somebody has to choose.
	Unresolved,
	/// Git does not know who signs the commits: `user.name` and `user.email` are not set.
	NoIdentity,
	/// Anything else, as git says it. It is for the person to read, not to decide on.
	Failed(String),
}

impl GitError {
	pub(crate) fn from_git(said: &[u8]) -> Self {
		let said = String::from_utf8_lossy(said);
		let has = |text: &str| said.contains(text);
		if has("not a git repository") || has("must be run in a work tree") {
			Self::NotARepository
		} else if has("dubious ownership") {
			Self::NotOwned
		} else if has(".lock': File exists") || has("but expected") {
			Self::Busy
		} else if has("Please tell me who you are")
			|| has("empty ident name")
			|| has("auto-detect email")
		{
			Self::NoIdentity
		} else {
			Self::Failed(said.trim().chars().take(2000).collect())
		}
	}
}

impl From<io::Error> for GitError {
	fn from(error: io::Error) -> Self {
		Self::Failed(error.to_string())
	}
}

/// Who signs the commits of a project: the name and the address.
pub(crate) fn identity(folder: &Path) -> Option<(String, String)> {
	let git = run::Git::new(folder);
	let value = |key| git.ask(["config", key]).ok().flatten();
	Some((value("user.name")?, value("user.email")?))
}

#[cfg(test)]
mod tests;
