//! How a copy was at each turn of the agent, to go back to it.
//!
//! A snapshot is a commit that no branch has: its files are those of the copy, also the ones
//! without a commit, and its parent is the commit the copy was at. It is made with an index of our
//! own, so the agent's git never notices.

use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

use super::{
	GitError, Repository, WorkCopy,
	apart::{Apart, Held},
	copies::{Tree, is_commit},
	run::Git,
};

/// What a turn leaves over this size is not source code, and copying it each time fills the disk.
const LARGEST_NEW_FILE: u64 = 64 * 1024 * 1024;
const MOST_KEPT: usize = 200;

pub(super) struct Snapshot {
	pub(super) id: String,
	/// The commit the copy was at.
	pub(super) head: String,
	number: u64,
	files: String,
	/// The branch it had checked out. Empty when it had none.
	pub(super) branch: String,
}

/// How to have a patch with nothing around what changed, and with all of it: the project can say that a file
/// has no text, or that only what is in one folder counts.
pub(super) const ONLY_ADDED: [&str; 9] = [
	"--patch",
	"--text",
	"--no-relative",
	"--unified=0",
	"--no-color",
	"--no-ext-diff",
	"--no-textconv",
	"--no-prefix",
	"--no-renames",
];

/// The lines that a patch adds, by file.
pub(super) fn added(patch: &[u8]) -> Vec<(String, String)> {
	let mut files: Vec<(String, String)> = Vec::new();
	let mut in_header = true;
	for line in patch.split(|byte| *byte == b'\n') {
		if line.starts_with(b"diff --git ") {
			in_header = true;
		} else if line.starts_with(b"@@") {
			in_header = false;
		} else if in_header {
			if let Some(name) = line.strip_prefix(b"+++ ") {
				let name = String::from_utf8_lossy(name);
				files.push((name.trim_end_matches('\t').to_owned(), String::new()));
			}
		} else if let (Some(line), Some((_, text))) = (line.strip_prefix(b"+"), files.last_mut()) {
			// A text of two bytes for each letter has one of them empty.
			let line = String::from_utf8_lossy(line);
			text.extend(line.chars().filter(|letter| *letter != '\0'));
			text.push('\n');
		}
	}
	files
}

impl Repository {
	/// Keeps how the copy is now, and gives the name to go back to it with.
	pub fn snapshot(&self, copy: &WorkCopy) -> Result<String, GitError> {
		let tree = self.tree(copy)?;
		let index = tree.index_to_snapshot()?;
		self.keep(&tree, &index)
	}

	/// The lines, by file, that a commit of everything there is now would add, which is more than what the agent
	/// may have chosen for it.
	pub(crate) fn additions(&self, copy: &WorkCopy) -> Result<Vec<(String, String)>, GitError> {
		let index = self.tree(copy)?.index_to_snapshot()?;
		let mut changes = vec!["diff-index", "--cached"];
		changes.extend(ONLY_ADDED);
		changes.push("HEAD");
		Ok(added(&index.run(changes)?))
	}

	/// What goes out when a commit is sent to a remote, with all the ones before it that are not there.
	pub(crate) fn leaving(
		&self,
		commit: &str,
		remote: &str,
	) -> Result<Vec<(String, String)>, GitError> {
		let there = format!("--remotes={remote}");
		self.git.adds_of(&[commit, "--not", &there])
	}

	/// Leaves the files of the copy as they were in a snapshot. The commits made since then are undone
	/// too, unless a server has them already. What the project ignores stays as it is. It gives the
	/// name of how the copy was before, which undoes this.
	pub fn go_back(&self, copy: &WorkCopy, snapshot: &str) -> Result<String, GitError> {
		let tree = self.tree(copy)?;
		let target = self
			.snapshots(&copy.branch)?
			.into_iter()
			.find(|known| known.id == snapshot)
			.ok_or(GitError::Gone)?;
		let held = tree.hold()?;
		let index = tree.index_to_snapshot()?;
		tree.keep_hidden(&index, &target.id)?;
		let before = self.keep(&tree, &index)?;

		// The commits first: if it can't be, nothing has been touched yet.
		let mut head = tree.git.line(["rev-parse", "--verify", "HEAD^{commit}"])?;
		if head != target.head
			&& tree.is_on_its_branch()?
			&& tree.branch()? == target.branch
			&& !tree.has_pushed(&head, &target.head)?
		{
			self.move_branch(&copy.branch, &target.head, Some(&head))?;
			head = target.head;
		}
		index.run(["read-tree", "--reset", "-u", &target.id])?;
		tree.unstage(&index, held, &head)?;
		Ok(before)
	}

	pub(super) fn keep(&self, tree: &Tree, index: &Git) -> Result<String, GitError> {
		let files = index.line(["write-tree"])?;
		let head = tree.git.line(["rev-parse", "--verify", "HEAD^{commit}"])?;
		let branch = tree.branch()?;
		let known = self.snapshots(&tree.origin.branch)?;
		let last = known.last();
		if let Some(last) = last
			&& (&last.files, &last.head, &last.branch) == (&files, &head, &branch)
		{
			return Ok(last.id.clone());
		}
		let mut command = tree.git.command(["commit-tree", "-p", &head, &files])?;
		for who in ["AUTHOR", "COMMITTER"] {
			command.env(format!("GIT_{who}_NAME"), "Astreo");
			command.env(format!("GIT_{who}_EMAIL"), "");
		}
		let id = tree.git.finish(command, format!("{branch}\n").as_bytes())?;
		let id = String::from_utf8_lossy(&id).trim().to_owned();
		let number = last.map_or(1, |last| last.number + 1);
		let folder = folder(&tree.origin.branch);
		let mut orders = format!("create {folder}{number}\0{id}\0");
		for old in known.iter().rev().skip(MOST_KEPT - 1) {
			orders += &format!("delete {folder}{}\0{}\0", old.number, old.id);
		}
		let command = self.git.command(["update-ref", "-z", "--stdin"])?;
		self.git.finish(command, orders.as_bytes())?;
		Ok(id)
	}

	pub(super) fn last_snapshot(&self, branch: &str) -> Result<Option<Snapshot>, GitError> {
		Ok(self.snapshots(branch)?.pop())
	}

	/// From the oldest to the newest.
	fn snapshots(&self, branch: &str) -> Result<Vec<Snapshot>, GitError> {
		let folder = folder(branch);
		let said = self.git.run([
			"for-each-ref",
			"--format=%(refname) %(objectname) %(tree) %(parent) %(contents:subject)",
			&folder,
		])?;
		let said = String::from_utf8_lossy(&said);
		let mut snapshots: Vec<_> = said
			.lines()
			.filter_map(|line| {
				let mut parts = line.splitn(5, ' ');
				let number = parts.next()?.strip_prefix(&folder)?.parse().ok()?;
				let (id, files, head) = (parts.next()?, parts.next()?, parts.next()?);
				let branch = parts.next().unwrap_or_default();
				is_commit(head).then(|| Snapshot {
					id: id.to_owned(),
					head: head.to_owned(),
					number,
					files: files.to_owned(),
					branch: branch.to_owned(),
				})
			})
			.collect();
		snapshots.sort_by_key(|snapshot| snapshot.number);
		Ok(snapshots)
	}

	pub(super) fn forget_snapshots(&self, branch: &str) -> Result<(), GitError> {
		let folder = folder(branch);
		let orders: String = self
			.snapshots(branch)?
			.iter()
			.map(|old| format!("delete {folder}{}\0{}\0", old.number, old.id))
			.collect();
		if !orders.is_empty() {
			let command = self.git.command(["update-ref", "-z", "--stdin"])?;
			self.git.finish(command, orders.as_bytes())?;
		}
		Ok(())
	}
}

fn folder(branch: &str) -> String {
	format!("refs/astreo/{branch}/")
}

impl Git {
	/// The lines, by file, that some commits add. What a later one takes away is there too, because it goes
	/// out all the same. What they say of themselves, as their message, has no file.
	pub(super) fn adds_of(&self, commits: &[&str]) -> Result<Vec<(String, String)>, GitError> {
		let mut lines = vec!["log", "--format=", "--diff-merges=first-parent"];
		lines.extend(ONLY_ADDED);
		lines.extend(commits);
		lines.push("--");
		let mut adds = added(&self.run(lines)?);
		let mut words = vec!["log", "--format=raw", "--no-patch"];
		words.extend(commits);
		words.push("--");
		let words = self.run(words)?;
		adds.push((String::new(), String::from_utf8_lossy(&words).into_owned()));
		Ok(adds)
	}
}

impl Tree {
	/// Puts also in an index the files that `target` would write over and that no snapshot has, because the
	/// project ignores them or they are too large.
	pub(super) fn keep_hidden(&self, index: &Apart, target: &str) -> Result<(), GitError> {
		let files = index.line(["write-tree"])?;
		let new = index.run([
			"diff-tree",
			"-r",
			"-z",
			"--name-only",
			"--no-renames",
			"--diff-filter=A",
			&files,
			target,
		])?;
		let mut hidden = Vec::new();
		for name in new.split(|byte| *byte == 0).filter(|name| !name.is_empty()) {
			let place = self.root.join(OsStr::from_bytes(name));
			if place.symlink_metadata().is_ok_and(|file| !file.is_dir()) {
				hidden.extend(name);
				hidden.push(0);
			}
		}
		self.add(index, &hidden)
	}

	/// Leaves the index of the agent's git as a commit has it, with what `index` knows of the files.
	pub(super) fn unstage(&self, index: &Apart, held: Held, commit: &str) -> Result<(), GitError> {
		index.run(["read-tree", "--reset", commit])?;
		held.put(index)
	}

	/// An index apart with all that is in the folder.
	pub(super) fn index_to_snapshot(&self) -> Result<Apart, GitError> {
		let mut index = self.apart()?;
		// A file can go away between git reading its name and the file.
		index.left = self
			.stage(&index, LARGEST_NEW_FILE)
			.or_else(|_| self.stage(&index, LARGEST_NEW_FILE))?;
		Ok(index)
	}

	pub(super) fn branch(&self) -> Result<String, GitError> {
		let branch = self.git.ask(["symbolic-ref", "-q", "HEAD"])?;
		Ok(branch.unwrap_or_default())
	}

	/// The copy has the branch of its task checked out, and not another or none.
	pub(super) fn is_on_its_branch(&self) -> Result<bool, GitError> {
		Ok(self.branch()? == format!("refs/heads/{}", self.origin.branch))
	}

	/// Whether a server has any of the commits that are in `head` and not in `before`.
	fn has_pushed(&self, head: &str, before: &str) -> Result<bool, GitError> {
		let count = |more: &[&str]| {
			let ask = ["rev-list", "--count", head, "--not", before];
			self.git.line(ask.iter().chain(more))
		};
		Ok(count(&[])? != count(&["--remotes"])?)
	}
}
