//! Repositories in a temporary folder, for the tests.

use std::{
	fs,
	path::{Path, PathBuf},
	process::Command,
	sync::atomic::{AtomicU32, Ordering},
};

pub(crate) struct Folder(pub PathBuf);

impl Folder {
	pub(crate) fn new() -> Self {
		static NEXT: AtomicU32 = AtomicU32::new(0);
		let path = std::env::temp_dir().join(format!(
			"astreo-test-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, Ordering::Relaxed)
		));
		fs::remove_dir_all(&path).ok();
		fs::create_dir_all(&path).unwrap();
		Self(path.canonicalize().unwrap())
	}

	/// A new repository on `main`, which no setting of the computer reaches.
	pub(crate) fn repository() -> Self {
		let folder = Self::new();
		folder.git(&["init", "-q", "-b", "main"]);
		folder
	}

	pub(crate) fn path(&self) -> &Path {
		&self.0
	}

	pub(crate) fn git(&self, args: &[&str]) {
		git_in(&self.0, args);
	}

	pub(crate) fn write(&self, path: &str, content: impl AsRef<[u8]>) {
		let path = self.0.join(path);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, content).unwrap();
	}

	pub(crate) fn commit(&self, message: &str) {
		self.git(&["add", "-A"]);
		self.git(&["commit", "-q", "-m", message]);
	}
}

pub(crate) fn git_in(folder: &Path, args: &[&str]) {
	let output = Command::new("git")
		.current_dir(folder)
		.args(args)
		.env("GIT_CONFIG_GLOBAL", "/dev/null")
		.env("GIT_CONFIG_NOSYSTEM", "1")
		.env("GIT_AUTHOR_NAME", "Ana")
		.env("GIT_AUTHOR_EMAIL", "ana")
		.env("GIT_COMMITTER_NAME", "Ana")
		.env("GIT_COMMITTER_EMAIL", "ana")
		.output()
		.unwrap();
	assert!(
		output.status.success(),
		"git {args:?}: {}",
		String::from_utf8_lossy(&output.stderr)
	);
}

impl Drop for Folder {
	fn drop(&mut self) {
		fs::remove_dir_all(&self.0).ok();
	}
}
