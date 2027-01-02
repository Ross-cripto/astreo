//! The one thing here that writes with git: pushing a task's branch.

use std::{path::Path, process::Command, time::Duration};

use super::{Error, GitHub, Repository, Slug, github::HOST, remote};
use crate::{
	GitError,
	git::run::Git,
	project::{
		self,
		cli::{RunError, git, run},
	},
};

const PUSH_TIMEOUT: Duration = Duration::from_secs(180);

fn of_git(error: project::Error) -> Error {
	match error {
		project::Error::NoGit => Error::NoGit,
		project::Error::TimedOut => Error::TimedOut,
		project::Error::NotARepository | project::Error::NotFound => Error::NoRemote,
		project::Error::Outside => Error::Failed("outside the project".into()),
		project::Error::NotOwned => Error::Failed("the repository is of another user".into()),
		project::Error::Failed(detail) => Error::Failed(detail),
	}
}

/// What `git` answers, or none when there is nothing of that name.
fn said(folder: &Path, args: &[&str]) -> Result<Option<String>, Error> {
	match git(folder, args) {
		Ok(output) => Ok(Some(String::from_utf8_lossy(&output).trim().to_owned())),
		Err(project::Error::Failed(_)) => Ok(None),
		Err(error) => Err(of_git(error)),
	}
}

/// The remote `branch` is pushed to, and the repository of GitHub it is.
pub(super) fn remote_of(folder: &Path, branch: Option<&str>) -> Result<(String, Slug), Error> {
	let names = git(folder, &["remote"]).map_err(of_git)?;
	let names = String::from_utf8_lossy(&names);
	let names: Vec<&str> = names
		.lines()
		.filter(|name| !name.starts_with('-'))
		.collect();
	let mut wanted = Vec::new();
	let keys = [
		branch.map(|branch| format!("branch.{branch}.pushRemote")),
		Some("remote.pushDefault".to_owned()),
		branch.map(|branch| format!("branch.{branch}.remote")),
	];
	for key in keys.into_iter().flatten() {
		wanted.extend(said(folder, &["config", "--get", &key])?);
	}
	wanted.push("origin".to_owned());
	let name = wanted
		.iter()
		.map(String::as_str)
		.find(|name| names.contains(name))
		.or_else(|| names.first().copied().filter(|_| names.len() == 1))
		.ok_or(Error::NoRemote)?;
	// Every address it pushes to must be the same repository.
	let urls =
		said(folder, &["remote", "get-url", "--push", "--all", name])?.ok_or(Error::NoRemote)?;
	let mut found = None;
	for url in urls.lines() {
		let (host, path, ssh) = remote::split_url(url);
		if !(remote::is_github(&host) || ssh && ssh_alias_of_github(&host)) {
			return Err(Error::NotGitHub { host });
		}
		let slug = remote::slug(&path).ok_or(Error::NoRemote)?;
		if found.as_ref().is_some_and(|known| *known != slug) {
			return Err(Error::Failed(
				"the remote pushes to two repositories".into(),
			));
		}
		found = Some(slug);
	}
	Ok((name.to_owned(), found.ok_or(Error::NoRemote)?))
}

/// Whether the repository of a folder is that one of GitHub.
pub(crate) fn is_at(folder: &Path, slug: &Slug) -> bool {
	// A folder inside another repository is only a part of it.
	folder.join(".git").exists() && remote_of(folder, None).is_ok_and(|(_, known)| known.is(slug))
}

/// Whether the settings of ssh say that `host` is GitHub, as with two accounts on one computer.
fn ssh_alias_of_github(host: &str) -> bool {
	if host.starts_with('-') || host.is_empty() {
		return false;
	}
	let mut command = Command::new("ssh");
	command.args(["-G", "--", host]);
	run(command, None, Duration::from_secs(5)).is_ok_and(|output| {
		String::from_utf8_lossy(&output.stdout)
			.lines()
			.filter_map(|line| line.strip_prefix("hostname "))
			.any(remote::is_github)
	})
}

impl GitHub {
	/// Pushes `commit` to the branch of a task, and only that. The default branch, `main`, `master`, those
	/// in `protected` and those GitHub protects are refused, and nothing is ever forced.
	///
	/// The repository's hooks do not run: an agent can write them, and this runs outside its box.
	pub fn push(
		&self,
		folder: &Path,
		repository: &Repository,
		branch: &str,
		commit: &str,
		protected: &[&str],
	) -> Result<(), Error> {
		check_branch(folder, repository, branch, protected)?;
		// The remote can have changed since the repository was read.
		let (_, slug) = remote_of(folder, Some(branch))?;
		if !slug
			.to_string()
			.eq_ignore_ascii_case(&repository.head.to_string())
		{
			return Err(Error::NoRemote);
		}
		if self.is_protected(&repository.head, branch)? {
			return Err(Error::Protected {
				branch: branch.to_owned(),
			});
		}
		push_ref(folder, &repository.remote, commit, branch)
	}
}

impl GitHub {
	/// Pushes one commit to a branch of the copy that the person has of a project of others, and
	/// nothing else. It goes with the account of `gh`, which is the one that they were told, and to the
	/// address that they were told, whatever git has for it.
	pub(crate) fn push_commit(
		&self,
		folder: &Path,
		repository: &Repository,
		commit: &str,
		branch: &str,
	) -> Result<(), Error> {
		check_branch(folder, repository, branch, &[])?;
		if self.is_protected(&repository.head, branch)? {
			return Err(Error::Protected {
				branch: branch.to_owned(),
			});
		}
		let (url, settings) = self.address(&repository.head)?;
		let reference = format!("{commit}:refs/heads/{branch}");
		push(folder, &settings, &url, &reference, branch)
	}

	/// Where a repository is, and what git is told to reach it with the account of `gh`, whatever the
	/// person or the project have for that address.
	pub(crate) fn address(&self, repository: &Slug) -> Result<(String, Vec<String>), Error> {
		let url = format!("{}/{repository}", self.web);
		let settings = vec![
			// The longest one wins, so what the person has for all of GitHub does not change it.
			format!("url.{url}.insteadOf={url}"),
			format!("url.{url}.pushInsteadOf={url}"),
			"credential.helper=".into(),
			format!("credential.https://{HOST}.helper="),
			format!(
				"credential.https://{HOST}.helper=!{} auth git-credential",
				self.in_shell()?
			),
		];
		Ok((url, settings))
	}
}

fn check_branch(
	folder: &Path,
	repository: &Repository,
	branch: &str,
	protected: &[&str],
) -> Result<(), Error> {
	let reference = format!("refs/heads/{branch}");
	let odd = branch.starts_with(['-', '+', '/'])
		|| branch.starts_with("refs/")
		|| branch.contains(':')
		|| branch == "HEAD";
	if odd || said(folder, &["check-ref-format", &reference])?.is_none() {
		return Err(Error::NotABranch);
	}
	let always = [
		"main",
		"master",
		&repository.default_branch,
		&repository.head_default_branch,
	];
	if always
		.iter()
		.chain(protected)
		.any(|name| name.eq_ignore_ascii_case(branch))
	{
		return Err(Error::Protected {
			branch: branch.to_owned(),
		});
	}
	Ok(())
}

fn push_ref(folder: &Path, remote: &str, commit: &str, branch: &str) -> Result<(), Error> {
	// A mirror would force every ref there is.
	let no_mirror = format!("remote.{remote}.mirror=false");
	let there = format!("refs/heads/{branch}");
	let reference = format!("{commit}:{there}");
	push(folder, &[no_mirror], remote, &reference, branch)?;
	// What `--set-upstream` does, which wants a branch. It arrived, with this or without it.
	let git = Git::new(folder);
	for (name, value) in [("remote", remote), ("merge", &there)] {
		_ = git.run([
			"config",
			"--local",
			&format!("branch.{branch}.{name}"),
			value,
		]);
	}
	Ok(())
}

pub(super) fn push(
	folder: &Path,
	settings: &[String],
	to: &str,
	reference: &str,
	branch: &str,
) -> Result<(), Error> {
	let mut arguments: Vec<&str> = settings.iter().flat_map(|it| ["-c", it]).collect();
	arguments.extend([
		"push",
		"--porcelain",
		"--no-verify",
		"--no-force",
		"--no-follow-tags",
		"--no-recurse-submodules",
	]);
	arguments.extend(["--end-of-options", to, reference]);
	let command = Git::going_out(folder)
		.command(arguments)
		.map_err(|error| match error {
			GitError::NoGit => Error::NoGit,
			GitError::NotARepository | GitError::Gone => Error::NoRemote,
			error => Error::Failed(format!("{error:?}")),
		})?;
	let output = run(command, None, PUSH_TIMEOUT).map_err(|error| match error {
		RunError::NotFound => Error::NoGit,
		RunError::TimedOut => Error::TimedOut,
		RunError::Io(detail) => Error::Failed(detail),
	})?;
	if output.code == Some(0) {
		return Ok(());
	}
	let said = format!(
		"{}\n{}",
		String::from_utf8_lossy(&output.stdout),
		output.stderr
	);
	Err(why_rejected(&said, branch))
}

fn why_rejected(said: &str, branch: &str) -> Error {
	let has = |words: &[&str]| words.iter().any(|word| said.contains(word));
	if has(&["protected branch", "GH006", "GH013"]) {
		Error::Protected {
			branch: branch.to_owned(),
		}
	} else if has(&["non-fast-forward", "fetch first"]) {
		Error::RemoteAhead
	} else if has(&[
		"Could not resolve host",
		"Could not resolve hostname",
		"Connection refused",
		"Connection timed out",
		"Operation timed out",
		"Network is unreachable",
	]) {
		Error::Offline
	} else if has(&[
		"Permission denied",
		"Permission to",
		"returned error: 403",
		"Authentication failed",
		"could not read Username",
		"Repository not found",
	]) {
		Error::NoPermission
	} else {
		Error::Failed(said.trim().to_owned())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::{Folder, git_in};

	#[test]
	fn a_branch_arrives_and_a_remote_that_moved_is_not_forced() {
		let there = Folder::new();
		git_in(there.path(), &["init", "-q", "--bare"]);
		let project = Folder::repository();
		project.write("a", "x");
		project.commit("one");
		project.git(&["switch", "-q", "-c", "task"]);
		let url = there.path().to_str().unwrap();
		project.git(&["remote", "add", "origin", url]);
		// A remote set up as a mirror, which would force and delete.
		project.git(&["config", "remote.origin.mirror", "true"]);
		git_in(
			there.path(),
			&["fetch", "-q", project.path().to_str().unwrap(), "main:kept"],
		);
		// Its agent makes another commit after what goes out was looked at.
		project.git(&["commit", "-q", "--allow-empty", "-m", "later"]);
		push_ref(project.path(), "origin", "task~1", "task").unwrap();
		project.git(&["reset", "-q", "--hard", "HEAD~1"]);
		let at = |name| said(project.path(), &["rev-parse", name]).unwrap();
		assert_eq!(at("task@{upstream}"), at("task"));
		git_in(there.path(), &["rev-parse", "--verify", "refs/heads/kept"]);

		project.git(&["commit", "-q", "--amend", "--allow-empty", "-m", "other"]);
		assert_eq!(
			push_ref(project.path(), "origin", "task", "task"),
			Err(Error::RemoteAhead)
		);
	}
}
