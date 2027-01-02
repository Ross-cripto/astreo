//! Git that works for a copy without writing where its task can.
//!
//! The index of a copy, where its `HEAD` is and the history of both are files that the agent can
//! change, and through a link in their place git would write in any file of the person. So each time
//! git changes something, it has all of that in a folder of ours: what is of the agent is read once,
//! without following anything, and what is new is left at the end in its place.

use std::{
	fs::{self, File},
	io::{self, ErrorKind, Read},
	ops::Deref,
	path::PathBuf,
	sync::atomic::{AtomicU64, Ordering},
};

use super::{
	GitError, Repository,
	copies::{Tree, is_commit},
	run::Git,
};
use crate::{Readers, replace, untrusted};

/// More than the index of any project there is.
const LARGEST_INDEX: u64 = 512 * 1024 * 1024;
const LARGEST_NOTE: u64 = 64 * 1024;
/// What git leaves of a merge, or of a commit brought from another branch, until there is a commit.
const UNFINISHED: [&str; 6] = [
	"MERGE_HEAD",
	"MERGE_MSG",
	"MERGE_MODE",
	"CHERRY_PICK_HEAD",
	"REVERT_HEAD",
	"AUTO_MERGE",
];

/// Git in a copy, with an index that is only its own. It goes away with this.
pub(super) struct Apart {
	git: Git,
	folder: PathBuf,
	/// What is in the copy, is not ignored, and did not go into the index.
	pub(super) left: Vec<String>,
}

impl Deref for Apart {
	type Target = Git;

	fn deref(&self) -> &Git {
		&self.git
	}
}

impl Drop for Apart {
	fn drop(&mut self) {
		_ = fs::remove_dir_all(&self.folder);
	}
}

/// The index of the agent's git, which nobody else changes while this is there.
pub(super) struct Held {
	index: PathBuf,
	lock: PathBuf,
	is_over: bool,
}

impl Held {
	/// Leaves in its place the index that another git made.
	pub(super) fn put(mut self, made: &Apart) -> Result<(), GitError> {
		// The lock was made by us, and a link that came after in its place goes away in the same way.
		let index = fs::read(made.folder.join("index"))?;
		replace(&self.lock, &index, Readers::Shared)?;
		fs::rename(&self.lock, &self.index)?;
		self.is_over = true;
		Ok(())
	}
}

impl Drop for Held {
	fn drop(&mut self) {
		if !self.is_over {
			_ = fs::remove_file(&self.lock);
		}
	}
}

impl Tree {
	/// Git with a copy of the index of the agent's, which has what is known of each file.
	pub(super) fn apart(&self) -> Result<Apart, GitError> {
		static TIMES: AtomicU64 = AtomicU64::new(0);
		let time = TIMES.fetch_add(1, Ordering::Relaxed);
		let folder = self.notes.join(format!("{}-{time}", std::process::id()));
		fs::create_dir_all(&folder)?;
		let index = folder.join("index");
		let apart = Apart {
			git: self.git.with_index(&index),
			folder,
			left: Vec::new(),
		};
		let theirs = match untrusted::open(&self.own, "index") {
			Ok(theirs) => theirs,
			Err(error) if error.kind() == ErrorKind::NotFound => return Ok(apart),
			Err(error) => return Err(error.into()),
		};
		let about = theirs.metadata()?;
		if about.len() > LARGEST_INDEX {
			return Err(io::Error::from(ErrorKind::FileTooLarge).into());
		}
		let mut ours = File::create_new(index)?;
		// Not `fs::copy`: in macOS it tells those who watch the first file that it changed, and we do.
		io::copy(&mut theirs.take(LARGEST_INDEX), &mut ours)?;
		// A file that changed in the second when the index was written looks the same as in it. Git knows by
		// the time of the index, and looks at what those files have.
		ours.set_modified(about.modified()?)?;
		Ok(apart)
	}

	/// The same at a commit, to make another one after it. No branch moves with it.
	pub(super) fn apart_at(&self, commit: &str) -> Result<Apart, GitError> {
		let mut apart = self.apart()?;
		let folder = &apart.folder;
		fs::write(folder.join("HEAD"), format!("{commit}\n"))?;
		for name in ["config.worktree", "MERGE_HEAD"] {
			let bytes = match untrusted::read(&self.own, name, LARGEST_NOTE) {
				Ok(bytes) => bytes,
				Err(error) if error.kind() == ErrorKind::NotFound => continue,
				Err(error) => return Err(error.into()),
			};
			fs::write(folder.join(name), bytes)?;
		}
		apart.git = apart.git.with_own(folder);
		Ok(apart)
	}

	/// Keeps the agent's git from changing its index, as git itself does it.
	pub(super) fn hold(&self) -> Result<Held, GitError> {
		let lock = self.own.join("index.lock");
		match File::create_new(&lock) {
			Ok(_) => Ok(Held {
				index: self.own.join("index"),
				lock,
				is_over: false,
			}),
			Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(GitError::Busy),
			Err(error) => Err(error.into()),
		}
	}

	/// A merge was going on, and its commit will have more than one parent.
	pub(super) fn is_merging(&self) -> bool {
		self.own.join("MERGE_HEAD").symlink_metadata().is_ok()
	}

	pub(super) fn end_merge(&self) {
		for name in UNFINISHED {
			_ = fs::remove_file(self.own.join(name));
		}
	}

	/// The last commit that the history of the copy names.
	pub(super) fn last_in_history(&self) -> Option<String> {
		let mut history = untrusted::open(&self.own, "logs/HEAD").ok()?;
		let length = history.metadata().ok()?.len();
		io::Seek::seek(
			&mut history,
			io::SeekFrom::Start(length.saturating_sub(LARGEST_NOTE)),
		)
		.ok()?;
		let mut end = Vec::new();
		history.take(LARGEST_NOTE).read_to_end(&mut end).ok()?;
		let end = String::from_utf8_lossy(&end);
		let commit = end.lines().next_back()?.split(' ').nth(1)?;
		is_commit(commit).then(|| commit.to_owned())
	}
}

impl Repository {
	/// Moves the branch of a copy, when it still is at `old`, and nothing else: its task could have made
	/// of its name another one for a branch of the person, or a link of its history.
	pub(super) fn move_branch(
		&self,
		branch: &str,
		new: &str,
		old: Option<&str>,
	) -> Result<(), GitError> {
		let name = format!("refs/heads/{branch}");
		match untrusted::open(&self.common.join("logs"), &name) {
			Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
			_ => {}
		}
		let mut order = vec!["update-ref", "--no-deref", &name, new];
		order.extend(old);
		self.git.run(order)?;
		Ok(())
	}
}
