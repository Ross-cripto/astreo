use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};

use super::{GitError, Repository, WorkCopy, copies::Tree, run::Git};

/// Where the branch of a copy is, compared with the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchState {
	/// What the copy has checked out: its own branch, unless the agent took another or none.
	pub branch: Option<String>,
	pub head: String,
	/// Files with changes that are in no commit.
	pub files: usize,
	/// Commits it has and the branch it started from does not, and the other way round.
	pub ahead: usize,
	pub behind: usize,
	/// Commits that no server has.
	pub to_push: usize,
	/// The server has a branch with this name.
	pub on_server: bool,
}

impl Repository {
	pub fn state(&self, copy: &WorkCopy) -> Result<BranchState, GitError> {
		let tree = self.tree(copy)?;
		let git = &tree.git;
		let head = git.line(["rev-parse", "--verify", "HEAD^{commit}"])?;
		let branch = git.ask(["symbolic-ref", "-q", "--short", "HEAD"])?;
		let onto = match &copy.onto {
			Some(onto) => self.newest(onto)?,
			None => None,
		};
		let onto = onto.unwrap_or_else(|| copy.base.clone());
		let sides = git.line([
			"rev-list",
			"--left-right",
			"--count",
			&format!("{head}...{onto}"),
		])?;
		let mut sides = sides.split('\t').map(|side| side.parse().unwrap_or(0));
		let to_push = git.line(["rev-list", "--count", &head, "--not", "--remotes"])?;
		let on_server = match &branch {
			Some(branch) => {
				let found = git.run([
					"for-each-ref",
					"--format=%(refname)",
					&format!("refs/remotes/*/{branch}"),
				])?;
				!found.is_empty()
			}
			None => false,
		};
		Ok(BranchState {
			files: tree.files_without_commit()?,
			branch,
			head,
			ahead: sides.next().unwrap_or(0),
			behind: sides.next().unwrap_or(0),
			to_push: to_push.parse().unwrap_or(0),
			on_server,
		})
	}

	/// Makes a commit, signed by the person, with all that changed in the copy but what the project
	/// ignores. None when there is nothing to put in it.
	pub fn commit_all(&self, copy: &WorkCopy, message: &str) -> Result<Option<String>, GitError> {
		let tree = self.tree(copy)?;
		let branch = &tree.origin.branch;
		if !tree.is_on_its_branch()? {
			return Err(GitError::OtherBranch);
		}
		let before = self.commit(&format!("refs/heads/{branch}"))?;
		let before = before.ok_or(GitError::Gone)?;
		let held = tree.hold()?;
		let git = tree.apart_at(&before)?;
		if !git.run(["ls-files", "--unmerged"])?.is_empty() {
			return Err(GitError::Unresolved);
		}
		tree.stage(&git, u64::MAX)?;
		let same = git.ask(["diff", "--cached", "--quiet", "HEAD"])?;
		if same.is_some() && !tree.is_merging() {
			return Ok(None);
		}
		let commit = git.command([
			"commit",
			"--quiet",
			"--no-verify",
			"--cleanup=whitespace",
			"--file=-",
		])?;
		git.finish(commit, message.as_bytes())?;
		let made = git.line(["rev-parse", "HEAD"])?;
		self.move_branch(branch, &made, Some(&before))?;
		held.put(&git)?;
		tree.end_merge();
		Ok(Some(made))
	}
}

impl Tree {
	pub(super) fn files_without_commit(&self) -> Result<usize, GitError> {
		let said = self.git.run([
			"status",
			"--porcelain",
			"-z",
			"--no-renames",
			"--untracked-files=all",
		])?;
		Ok(said
			.split(|byte| *byte == 0)
			.filter(|entry| !entry.is_empty())
			.count())
	}

	/// Puts in an index all that changed in the copy. A repository inside it, which git would take as
	/// a commit of something it cannot find later, stays out, and so do new files of more than
	/// `largest` bytes. It gives the names of both.
	pub(super) fn stage(&self, git: &Git, largest: u64) -> Result<Vec<String>, GitError> {
		git.run(["add", "--update", "--", "."])?;
		let new = git.run(["ls-files", "--others", "--exclude-standard", "-z"])?;
		let (mut names, mut left) = (Vec::with_capacity(new.len()), Vec::new());
		for name in new.split(|byte| *byte == 0).filter(|name| !name.is_empty()) {
			let file = fs::symlink_metadata(self.root.join(OsStr::from_bytes(name)));
			if name.ends_with(b"/") || file.as_ref().is_ok_and(|file| file.len() > largest) {
				left.push(String::from_utf8_lossy(name).into_owned());
			} else if file.is_ok() {
				names.extend(name);
				names.push(0);
			}
		}
		self.add(git, &names)?;
		Ok(left)
	}

	/// How many repositories the project has inside of itself that are here with their own history, which
	/// git keeps next to the index of the copy.
	pub(super) fn inner_repositories(&self, git: &Git) -> Result<usize, GitError> {
		let all = git.run(["ls-files", "--stage", "-z"])?;
		let inner = all.split(|byte| *byte == 0).filter(|entry| {
			let name = entry.splitn(2, |byte| *byte == b'\t').nth(1);
			entry.starts_with(b"160000 ")
				&& name.is_some_and(|name| {
					let git = self.root.join(OsStr::from_bytes(name)).join(".git");
					git.symlink_metadata().is_ok()
				})
		});
		Ok(inner.count())
	}

	/// Adds files to an index by name, each one ended by a zero, also those the project ignores.
	pub(super) fn add(&self, git: &Git, names: &[u8]) -> Result<(), GitError> {
		if names.is_empty() {
			return Ok(());
		}
		let command = git.command(["update-index", "--add", "--remove", "-z", "--stdin"])?;
		git.finish(command, names)?;
		Ok(())
	}
}
