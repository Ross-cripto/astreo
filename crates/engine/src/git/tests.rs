//! With real repositories, in folders that go away with each test.

use std::{
	fs,
	path::{Path, PathBuf},
	process::Command,
};

use tempfile::TempDir;

use super::*;

struct Project {
	_home: TempDir,
	folder: PathBuf,
	copies: PathBuf,
}

/// Runs git as a person does, with nothing of the computer where the tests run.
fn git(folder: &Path, arguments: &[&str]) -> String {
	let output = Command::new("git")
		.args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
		.args([
			"-c",
			"init.defaultBranch=main",
			"-c",
			"protocol.file.allow=always",
		])
		.args(arguments)
		.current_dir(folder)
		.env("GIT_CONFIG_GLOBAL", "/dev/null")
		.env("GIT_CONFIG_NOSYSTEM", "1")
		.env("LC_ALL", "C")
		.env_remove("GIT_DIR")
		.env_remove("GIT_WORK_TREE")
		.env_remove("GIT_INDEX_FILE")
		.output()
		.unwrap();
	assert!(
		output.status.success(),
		"git {arguments:?}: {}",
		String::from_utf8_lossy(&output.stderr)
	);
	String::from_utf8(output.stdout)
		.unwrap()
		.trim_end()
		.to_owned()
}

fn write(folder: &Path, name: &str, text: &str) {
	let path = folder.join(name);
	fs::create_dir_all(path.parent().unwrap()).unwrap();
	fs::write(path, text).unwrap();
}

fn read(folder: &Path, name: &str) -> String {
	fs::read_to_string(folder.join(name)).unwrap()
}

fn commit(folder: &Path, message: &str) -> String {
	git(folder, &["add", "-A"]);
	git(folder, &["commit", "-q", "-m", message]);
	git(folder, &["rev-parse", "HEAD"])
}

impl Project {
	/// A repository with one commit and a few files.
	fn new() -> Self {
		let project = Self::empty();
		git(&project.folder, &["init", "-q"]);
		git(&project.folder, &["config", "user.name", "Ada"]);
		git(
			&project.folder,
			&["config", "user.email", "ada@example.com"],
		);
		write(&project.folder, "src/a.ts", "export const a = 1;\n");
		write(&project.folder, "src/b.ts", "export const b = 1;\n");
		write(&project.folder, ".gitignore", "node_modules/\n*.log\n");
		commit(&project.folder, "first");
		project
	}

	fn empty() -> Self {
		let home = tempfile::tempdir().unwrap();
		let root = home.path().canonicalize().unwrap();
		let folder = root.join("recetas");
		fs::create_dir(&folder).unwrap();
		Self {
			folder,
			copies: root.join("copies"),
			_home: home,
		}
	}

	fn open(&self) -> Repository {
		Repository::open(&self.folder, &self.copies).unwrap()
	}
}

mod begin;
mod changes;
mod copies;
mod hostile;
mod live;
mod snapshots;
