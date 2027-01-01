//! Where a copy writes when it commits, which in a worktree isn't the copy but the project.

use std::{
	fs,
	path::{Component, Path, PathBuf},
};

/// What the `.git` of a copy is.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Repository {
	None,
	/// The copy has a repository of its own.
	Whole,
	/// The copy is a worktree of the project.
	Worktree(Worktree),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Worktree {
	/// The `.git` of the project, that all its worktrees share.
	pub common: PathBuf,
	/// What is only of this one: `.git/worktrees/<name>`.
	pub own: PathBuf,
	/// As it is written in `.git`: `refs/heads/fix/login`. `None` also when the repository keeps its
	/// branches together in one file, which can't be opened for only one.
	pub branch: Option<PathBuf>,
}

/// The `.git` doesn't lead to a repository that knows this copy, or the branch has no possible name.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unknown;

/// Follows the `.git` of the copy, which has to be a real path.
pub(super) fn of(copy: &Path, branch: Option<&str>) -> Result<Repository, Unknown> {
	let pointer = copy.join(".git");
	let kind = match fs::symlink_metadata(&pointer) {
		Ok(about) => about.file_type(),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Repository::None),
		Err(_) => return Err(Unknown),
	};
	if kind.is_dir() {
		return Ok(Repository::Whole);
	}
	if !kind.is_file() {
		return Err(Unknown);
	}
	let own = text(&pointer)?
		.strip_prefix("gitdir: ")
		.map(PathBuf::from)
		.ok_or(Unknown)?;
	let own = copy.join(own).canonicalize().map_err(|_| Unknown)?;
	let common = own
		.join(text(&own.join("commondir"))?)
		.canonicalize()
		.map_err(|_| Unknown)?;
	// Both sides have to know each other. If not, a `.git` that someone wrote would choose what opens.
	let back = own
		.join(text(&own.join("gitdir"))?)
		.canonicalize()
		.map_err(|_| Unknown)?;
	if own.parent() != Some(&common.join("worktrees")) || back != pointer {
		return Err(Unknown);
	}
	let branch = branch
		.map(|branch| reference(branch).ok_or(Unknown))
		.transpose()?;
	let branch = branch.filter(|_| !common.join("reftable").exists());
	Ok(Repository::Worktree(Worktree {
		common,
		own,
		branch,
	}))
}

fn text(file: &Path) -> Result<String, Unknown> {
	fs::read_to_string(file)
		.map(|text| text.trim_end_matches('\n').to_owned())
		.map_err(|_| Unknown)
}

fn reference(branch: &str) -> Option<PathBuf> {
	let plain = Path::new(branch)
		.components()
		.all(|part| matches!(part, Component::Normal(_)));
	(plain && !branch.is_empty()).then(|| Path::new("refs/heads").join(branch))
}

#[cfg(test)]
pub(super) mod tests {
	use std::process::Command;

	use super::*;

	/// A project with a commit, in `project`, and a worktree in `copy` with the branch `astreo/task`.
	pub(in crate::sandbox) fn project_with_copy(root: &Path) {
		let git = |folder: &Path, arguments: &[&str]| {
			let done = Command::new("git")
				.args([
					"-c",
					"user.name=A",
					"-c",
					"user.email=a@example.com",
					"-c",
					"init.defaultBranch=main",
				])
				.args(arguments)
				.current_dir(folder)
				.env("GIT_CONFIG_GLOBAL", "/dev/null")
				.output()
				.unwrap();
			assert!(done.status.success(), "{done:?}");
		};
		let project = root.join("project");
		fs::create_dir_all(&project).unwrap();
		git(&project, &["init", "-q"]);
		fs::write(project.join("a.txt"), "one\n").unwrap();
		git(&project, &["add", "."]);
		git(&project, &["commit", "-qm", "first"]);
		git(
			&project,
			&["worktree", "add", "-q", "-b", "astreo/task", "../copy"],
		);
	}

	#[test]
	fn a_worktree_leads_to_its_project_and_its_branch() {
		let root = tempfile::tempdir().unwrap();
		let root = root.path().canonicalize().unwrap();
		project_with_copy(&root);
		let common = root.join("project/.git");
		assert_eq!(
			of(&root.join("copy"), Some("astreo/task")),
			Ok(Repository::Worktree(Worktree {
				own: common.join("worktrees/copy"),
				common,
				branch: Some("refs/heads/astreo/task".into()),
			}))
		);
		assert_eq!(of(&root.join("project"), None), Ok(Repository::Whole));
		assert_eq!(of(&root, None), Ok(Repository::None));
	}

	#[test]
	fn a_pointer_that_the_project_does_not_know_opens_nothing() {
		let root = tempfile::tempdir().unwrap();
		let root = root.path().canonicalize().unwrap();
		project_with_copy(&root);
		let other = root.join("other");
		fs::create_dir(&other).unwrap();
		fs::copy(root.join("copy/.git"), other.join(".git")).unwrap();
		assert_eq!(of(&other, None), Err(Unknown));
		fs::write(other.join(".git"), "gitdir: ../project/.git\n").unwrap();
		assert_eq!(of(&other, None), Err(Unknown));
	}

	#[test]
	fn only_a_branch_is_a_branch() {
		assert_eq!(reference("a/b"), Some("refs/heads/a/b".into()));
		for branch in ["", "..", "../tags/a", "a/../../../config", "/etc"] {
			assert_eq!(reference(branch), None, "{branch}");
		}
	}
}
