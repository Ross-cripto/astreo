//! The first time that a project goes to a server: what would go, and where it says that it is after.

use super::{
	GitError, Repository, Start,
	snapshots::{ONLY_ADDED, added},
};

/// What a project has that no server does.
pub(crate) struct First {
	pub branch: String,
	pub commit: String,
	/// The lines, by file, of every commit, also those that a later one takes away.
	pub adds: Vec<(String, String)>,
}

impl Repository {
	/// The main branch with all its history, and nothing else that there is.
	pub(crate) fn first(&self) -> Result<First, GitError> {
		let (commit, branch) = self.start(Start::DefaultBranch)?;
		let mut log = vec![
			"-c",
			"log.showRoot=true",
			"log",
			"--format=",
			"--diff-merges=first-parent",
		];
		log.extend(ONLY_ADDED);
		log.extend([commit.as_str(), "--"]);
		let adds = added(&self.git.run(log)?);
		Ok(First {
			branch: branch.ok_or(GitError::Gone)?,
			commit,
			adds,
		})
	}

	/// The project is a folder of a repository that has more.
	pub(crate) fn is_part(&self) -> bool {
		!self.inside.as_os_str().is_empty()
	}

	pub(crate) fn remotes(&self) -> Result<Vec<String>, GitError> {
		let names = self.git.run(["remote"])?;
		let names = String::from_utf8_lossy(&names);
		Ok(names.lines().map(str::to_owned).collect())
	}

	/// Writes that what was sent is in `address`, as git does after its first push.
	pub(crate) fn keep_origin(&self, address: &str, first: &First) -> Result<(), GitError> {
		let First { branch, commit, .. } = first;
		let theirs = format!("refs/remotes/origin/{branch}");
		let settings = [
			("remote.origin.url".to_owned(), address),
			(
				"remote.origin.fetch".into(),
				"+refs/heads/*:refs/remotes/origin/*",
			),
			(format!("branch.{branch}.remote"), "origin"),
			(
				format!("branch.{branch}.merge"),
				&format!("refs/heads/{branch}"),
			),
		];
		for (key, value) in settings {
			self.git.run(["config", "--local", &key, value])?;
		}
		self.git.run(["update-ref", &theirs, commit])?;
		self.git
			.run(["symbolic-ref", "refs/remotes/origin/HEAD", &theirs])?;
		Ok(())
	}
}
