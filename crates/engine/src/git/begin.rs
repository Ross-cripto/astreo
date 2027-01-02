//! The first commit of a project, without which there is nothing to make a copy of.

use std::{collections::BTreeSet, ffi::OsStr, fs, os::unix::ffi::OsStrExt, path::Path};

use super::{GitError, run::Git};

/// What nobody wants in a commit, for a project that does not say yet what it ignores: what is made
/// again from the rest, and what is secret.
const LEFT_OUT: &[&str] = &[
	".DS_Store",
	"node_modules",
	"__pycache__",
	".venv",
	".env",
	".env.*",
	"!.env.example",
	"*.pem",
	"*.key",
];
/// What programs leave in a folder that is only a cache, such as what a compiler makes.
const CACHE: &[u8] = b"CACHEDIR.TAG";
/// No server takes a bigger file.
const LARGEST: u64 = 100 * 1024 * 1024;

/// Leaves a project with a repository and a commit in it, whatever it lacks of both. What it already
/// has is not touched.
pub(crate) fn begin(project: &Path) -> Result<(), GitError> {
	if !project.is_dir() {
		return Err(GitError::Gone);
	}
	let mut git = Git::new(project);
	let has_own = match git.line(["rev-parse", "--show-prefix"]) {
		// Inside the repository of another thing, which may not have this folder.
		Ok(inside) if !inside.is_empty() && has_commit(&git)? => git
			.ask([
				"cat-file",
				"-e",
				&format!("HEAD:{}", inside.trim_end_matches('/')),
			])?
			.is_some(),
		Ok(_) => true,
		Err(GitError::NotARepository) => false,
		Err(error) => return Err(error),
	};
	if !has_own {
		let branch = match git.ask(["config", "init.defaultBranch"])? {
			Some(_) => None,
			None => Some("--initial-branch=main"),
		};
		git.run(["init", "--quiet"].into_iter().chain(branch))?;
		git = Git::new(project);
	}
	if has_commit(&git)? {
		return Ok(());
	}
	let names = worth_keeping(project, &git)?;
	if !names.is_empty() {
		let add = git.command(["update-index", "--add", "-z", "--stdin"])?;
		git.finish(add, &names)?;
	}
	match commit(&git, &[]) {
		// Who never used git has not said who they are, and this commit is not theirs either.
		Err(GitError::NoIdentity) => commit(
			&git,
			&[
				"-c",
				"user.name=Astreo",
				"-c",
				"user.email=astreo@localhost",
			],
		),
		done => done,
	}
}

fn has_commit(git: &Git) -> Result<bool, GitError> {
	let head = git.ask(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
	Ok(head.is_some())
}

fn commit(git: &Git, settings: &[&str]) -> Result<(), GitError> {
	let commit = [
		"commit",
		"--quiet",
		"--no-verify",
		"--allow-empty",
		"--message=First commit",
	];
	git.run(settings.iter().chain(&commit)).map(|_| ())
}

/// The names of the files for the first commit, each one ended by a zero.
fn worth_keeping(project: &Path, git: &Git) -> Result<Vec<u8>, GitError> {
	let out = LEFT_OUT.iter().flat_map(|name| ["--exclude", name]);
	let list = ["ls-files", "--others", "--exclude-standard", "-z"];
	let found = git.run(list.into_iter().chain(out))?;
	let files = || found.split(|byte| *byte == 0);
	let caches: BTreeSet<&[u8]> = files()
		.filter_map(|name| name.strip_suffix(CACHE))
		.collect();
	let is_in_cache = |name: &[u8]| {
		let folders = (1..=name.len()).filter(|end| name[end - 1] == b'/');
		folders
			.map(|end| &name[..end])
			.any(|folder| caches.contains(folder))
	};
	let mut names = Vec::with_capacity(found.len());
	for name in files() {
		let fits = || {
			fs::symlink_metadata(project.join(OsStr::from_bytes(name)))
				.is_ok_and(|file| !file.is_file() || file.len() <= LARGEST)
		};
		// A repository inside it can't be found later from a commit.
		if !name.is_empty() && !name.ends_with(b"/") && !is_in_cache(name) && fits() {
			names.extend(name);
			names.push(0);
		}
	}
	Ok(names)
}
