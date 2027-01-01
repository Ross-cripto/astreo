//! The slow part of starting a task, each step in a thread of its own.

use std::{
	fs, io,
	os::unix::fs::DirBuilderExt,
	path::{Path, PathBuf},
	process::Command,
};

use super::Halt;
use crate::{
	Agent, GitError, Repository, Start, TaskId, WorkCopy, agent,
	sandbox::{Enclosure, HostRule, Wall, WallError},
};

/// Where the things of a task are, in the folder of Astreo.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
	/// The copies of all the projects.
	pub copies: PathBuf,
	/// Only of this task: its home inside the wall.
	private: PathBuf,
	/// Where each agent keeps its sign-in and its sessions. They are not the ones it has outside,
	/// which nothing behind a wall can read.
	accounts: PathBuf,
	/// The folder of Astreo, where the adapters go.
	data: PathBuf,
}

impl Folders {
	pub fn new(data: PathBuf, task: TaskId) -> Self {
		Self {
			copies: data.join("copies"),
			private: data.join("tasks").join(task.0.to_string()),
			accounts: data.join("accounts"),
			data,
		}
	}

	#[cfg(test)]
	pub fn data(&self) -> &Path {
		&self.data
	}
}

pub(crate) struct Job {
	pub agent: Agent,
	pub copy: WorkCopy,
	pub folders: Folders,
}

/// An agent ready to start, and the wall it starts behind.
pub(crate) struct Brought {
	pub command: Command,
	pub wall: Enclosure,
}

/// The copy the task had, brought back if it was deleted, or a new one.
pub(super) fn copy(
	project: &Path,
	copies: &Path,
	title: &str,
	known: Option<WorkCopy>,
) -> Result<WorkCopy, GitError> {
	let repository = Repository::open(project, copies)?;
	if let Some(copy) = known {
		match repository.recover(&copy) {
			Ok(_) => return Ok(copy),
			// Neither the folder nor the branch are there: what it had is lost.
			Err(GitError::Gone) => {}
			Err(error) => return Err(error),
		}
	}
	repository.create(title, Start::CheckedOut)
}

/// Finds the agent and puts the wall up around the copy.
pub(crate) fn bring(job: &Job) -> Result<Brought, Halt> {
	let installed = agent::find(job.agent).map_err(Halt::Agent)?;
	let adapter = agent::prepare(&installed, &job.folders.data).map_err(Halt::Adapter)?;
	let (name, variable) = match job.agent {
		Agent::Codex => ("codex", "CODEX_HOME"),
		_ => ("claude", "CLAUDE_CONFIG_DIR"),
	};
	let account = job.folders.accounts.join(name);
	let mut wall = wall(job, &account)?;
	wall.hosts = hosts(job.agent);
	wall.readable = adapter.reads().map(Path::to_owned).into();
	wall.environment.push((variable.into(), account.into()));
	let wall = Enclosure::raise(wall).map_err(Halt::Wall)?;
	let mut command = wall
		.command(adapter.program(), [""; 0])
		.map_err(Halt::Wall)?;
	adapter.fill(&mut command);
	Ok(Brought { command, wall })
}

/// What every task has inside: its copy, its home and the account of its agent.
pub(super) fn wall(job: &Job, account: &Path) -> Result<Wall, Halt> {
	for folder in [&*job.folders.private, account] {
		private_folder(folder).map_err(|error| Halt::Wall(WallError::from(error)))?;
	}
	let mut wall = Wall::new(&job.copy.root, &job.folders.private);
	wall.branch = Some(job.copy.branch.clone());
	wall.writable = vec![account.to_owned()];
	wall.path = agent::person_path();
	if let Some((name, email)) = crate::git::identity(&job.copy.root) {
		wall.environment = [
			("GIT_AUTHOR_NAME", &name),
			("GIT_AUTHOR_EMAIL", &email),
			("GIT_COMMITTER_NAME", &name),
			("GIT_COMMITTER_EMAIL", &email),
		]
		.map(|(variable, value)| (variable.into(), value.into()))
		.into();
	}
	Ok(wall)
}

fn private_folder(folder: &Path) -> io::Result<()> {
	fs::DirBuilder::new()
		.recursive(true)
		.mode(0o700)
		.create(folder)
}

/// What an agent has to reach to work, and where the libraries of each language come from.
fn hosts(agent: Agent) -> Vec<HostRule> {
	let own: &[&str] = match agent {
		Agent::Codex => &["chatgpt.com", "api.openai.com", "auth.openai.com"],
		_ => &[
			"api.anthropic.com",
			"claude.ai",
			"platform.claude.com",
			"console.anthropic.com",
		],
	};
	const LIBRARIES: &[&str] = &[
		"registry.npmjs.org",
		"registry.yarnpkg.com",
		"pypi.org",
		"files.pythonhosted.org",
		"crates.io",
		"index.crates.io",
		"static.crates.io",
		"proxy.golang.org",
		"sum.golang.org",
		"rubygems.org",
		"index.rubygems.org",
		"repo.packagist.org",
		"repo.maven.apache.org",
		"repo1.maven.org",
		"plugins.gradle.org",
	];
	own.iter()
		.chain(LIBRARIES)
		.map(|host| host.parse().expect("they are names of hosts"))
		.collect()
}
