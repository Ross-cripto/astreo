//! How a copy was at each turn of the agent, to go back to it.
//!
//! A snapshot is a commit that no branch has: its files are those of the copy, also the ones
//! without a commit, and its parent is the commit the copy was at. It is made with an index of our
//! own, so the agent's git never notices.

use std::{ffi::OsStr, fs, io, os::unix::ffi::OsStrExt, path::PathBuf};

use super::{
	GitError, Repository, WorkCopy,
	copies::{Tree, is_commit},
	run::Git,
};

const INDEX: &str = "astreo-index";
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
	branch: String,
}

/// How to have a patch with nothing around what changed.
pub(super) const ONLY_ADDED: [&str; 7] = [
	"--patch",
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
			text.push_str(&String::from_utf8_lossy(line));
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

	/// The lines, by file, of every commit that a server would get from the branch of the copy. One
	/// that a later commit takes away is there too, because it goes out all the same.
	pub(crate) fn leaving(&self, copy: &WorkCopy) -> Result<Vec<(String, String)>, GitError> {
		let others = format!("--exclude={}", copy.branch);
		let mut commits = vec!["log", "--format=", "--diff-merges=first-parent"];
		commits.extend(ONLY_ADDED);
		commits.extend(["HEAD", "--not", &others, "--branches", "--remotes", "--"]);
		Ok(added(&self.tree(copy)?.git.run(commits)?))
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
		let index = tree.index_to_snapshot()?;
		// A file that was not ignored then and is now would be lost: it is in no snapshot.
		let files = index.line(["write-tree"])?;
		let back = index.run([
			"diff-tree",
			"-r",
			"-z",
			"--name-only",
			"--no-renames",
			"--diff-filter=A",
			&files,
			&target.id,
		])?;
		let mut hidden = Vec::new();
		for name in back
			.split(|byte| *byte == 0)
			.filter(|name| !name.is_empty())
		{
			let place = tree.root.join(OsStr::from_bytes(name));
			if place.symlink_metadata().is_ok_and(|file| !file.is_dir()) {
				hidden.extend(name);
				hidden.push(0);
			}
		}
		tree.add(&index, &hidden)?;
		let before = self.keep(&tree, &index)?;

		// The commits first: if another git is working, nothing has been touched yet.
		let head = tree.git.line(["rev-parse", "--verify", "HEAD^{commit}"])?;
		let mut reset = vec!["reset", "--quiet", "--mixed"];
		if head != target.head
			&& tree.branch()? == target.branch
			&& !tree.has_pushed(&head, &target.head)?
		{
			reset.push(&target.head);
		}
		tree.git.run(reset)?;
		index.run(["read-tree", "--reset", "-u", &target.id])?;
		Ok(before)
	}

	fn keep(&self, tree: &Tree, index: &Git) -> Result<String, GitError> {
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

impl Tree {
	/// Leaves the files of a copy as they are in a snapshot, and its commits and its index as they are.
	pub(super) fn put(&self, snapshot: &str) -> Result<(), GitError> {
		let index = self.index_to_snapshot()?;
		index.run(["read-tree", "--reset", "-u", snapshot])?;
		Ok(())
	}

	/// An index apart with all that is in the folder.
	pub(super) fn index_to_snapshot(&self) -> Result<Git, GitError> {
		self.index_named(INDEX)
	}

	pub(super) fn index_named(&self, name: &str) -> Result<Git, GitError> {
		let index = self.own_index(name)?;
		let git = self.git.with_index(&index);
		// A file can go away between git reading its name and the file.
		self.stage(&git, LARGEST_NEW_FILE)
			.or_else(|_| self.stage(&git, LARGEST_NEW_FILE))?;
		Ok(git)
	}

	/// A copy of the index of the agent's git, which has what git knows of each file.
	fn own_index(&self, name: &str) -> Result<PathBuf, GitError> {
		let failed = |error: io::Error| GitError::Failed(error.to_string());
		let index = self.own.join(name);
		// Not `fs::copy`: in macOS it tells those who watch the first file that it changed, and we do.
		let theirs = self.own.join("index");
		match fs::read(&theirs) {
			Ok(bytes) => {
				fs::write(&index, bytes).map_err(failed)?;
				// A file that changed in the second when the index was written looks the same as in it. Git
				// knows by the time of the index, and looks at what those files have.
				let time = fs::metadata(theirs).and_then(|file| file.modified());
				let copy = fs::File::options().write(true).open(&index);
				copy.and_then(|copy| copy.set_modified(time?))
					.map_err(failed)?;
			}
			Err(error) if error.kind() == io::ErrorKind::NotFound => _ = fs::remove_file(&index),
			Err(error) => return Err(failed(error)),
		}
		Ok(index)
	}

	fn branch(&self) -> Result<String, GitError> {
		let branch = self.git.ask(["symbolic-ref", "-q", "HEAD"])?;
		Ok(branch.unwrap_or_default())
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
