//! The slow part of starting a task, each step in a thread of its own.

use std::{
	ffi::OsString,
	fs, io,
	os::unix::fs::DirBuilderExt,
	path::{Path, PathBuf},
	process::Command,
	sync::Arc,
	thread,
};

use super::{
	Halt,
	apart::{self, Walls},
	shell,
};
use crate::{
	Agent, GitError, Repository, Start, TaskId, WorkCopy,
	agent::{self, Account},
	computer::Apart,
	keys::TaskKeys,
	sandbox::{Enclosure, HostRule, Wall, WallError, Who},
	tools::Door,
};

/// Where the things of a task are, in the folder of Astreo.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
	/// The copies of all the projects.
	pub copies: PathBuf,
	/// Only of this task: its home inside the wall.
	pub private: PathBuf,
	/// The same for the code of others, which is never where its agent is.
	pub apart: PathBuf,
	/// The folder of Astreo, where the adapters and the accounts of the agents go.
	data: PathBuf,
	/// How the shells of the terminals begin.
	pub shells: PathBuf,
	/// The programs of the guardrails, as they are for this task.
	pub scripts: PathBuf,
}

/// In the folder of Astreo, the homes of the boxes where the code of others runs.
pub(crate) const APART: &str = "apart";

impl Folders {
	pub fn new(data: PathBuf, task: TaskId) -> Self {
		Self {
			copies: data.join("copies"),
			private: data.join("tasks").join(task.0.to_string()),
			apart: data.join(APART).join(task.0.to_string()),
			shells: data.join("shells"),
			scripts: data.join("checks").join(task.0.to_string()),
			data,
		}
	}

	/// Those of an agent that looks at the task from a nest of its own.
	pub fn of_visit(&self, nest: &Path) -> Self {
		Self {
			private: nest.join("private"),
			apart: nest.join("apart"),
			scripts: nest.join("checks"),
			..self.clone()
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
	/// Those of its project, for its wall.
	pub keys: Option<Arc<TaskKeys>>,
	/// Its project is of others.
	pub others: bool,
	/// Where the code of others can bring packages from.
	pub packages: Vec<HostRule>,
	/// It is for an agent that only looks, in a copy that reads from here the objects of its repository.
	pub objects: Option<PathBuf>,
}

/// An agent ready to start: what gives its command once the wall is at hand.
///
/// To bring one can take minutes, and who waits for it can't hold the wall: closing the task ends it.
pub(crate) type Brought = Box<dyn FnOnce(&Enclosure) -> Result<Command, WallError> + Send>;

/// The copy the task had, brought back if it was deleted, or a new one.
pub(super) fn copy(
	project: &Path,
	copies: &Path,
	title: &str,
	base: Start,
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
	repository.create(title, base)
}

/// Puts up around the copy what it needs: one wall, or two when its code is of others.
pub(crate) fn raise(job: &Job) -> Result<Walls, Halt> {
	// What others wrote does not run for one that only looks.
	if !job.others || job.objects.is_some() {
		return raise_agent(job).map(Walls::one);
	}
	thread::scope(|scope| {
		let code = scope.spawn(|| apart::raise(job));
		let agent = raise_agent(job)?;
		let code = code.join().unwrap_or(Err(Halt::Wall(WallError::Leaks)))?;
		Ok(Walls::two(agent, code))
	})
}

/// Puts a wall up around the copy, with the place of its agent ready inside.
fn raise_agent(job: &Job) -> Result<Enclosure, Halt> {
	let account = Account::of(job.agent, &job.folders.data);
	let adapters = job.folders.data.join("adapters");
	private_folder(&adapters).map_err(|error| Halt::Wall(error.into()))?;
	let sealed = account.settle().map_err(|error| Halt::Wall(error.into()))?;
	let mut wall = wall(job, &account.folder)?;
	wall.sealed = sealed;
	#[cfg(target_os = "macos")]
	give_tools(&job.folders, &job.folders.private);
	wall.hosts = if job.others || job.objects.is_some() {
		own_hosts(job.agent)
	} else {
		hosts(job.agent)
	};
	wall.readable.push(adapters);
	let (name, folder) = account.variable();
	wall.environment.push((name.into(), folder.into()));
	Enclosure::raise(wall).map_err(Halt::Wall)
}

/// Where the developer tools of macOS note which Xcode they are of.
#[cfg(target_os = "macos")]
const TOOLS: &str = "xcrun_db";

/// Finds the developer tools of macOS once, which takes seconds, so that no task has to.
#[cfg(target_os = "macos")]
pub(crate) fn find_tools(data: &Path) {
	use std::process::Stdio;

	let (found, half) = (data.join(TOOLS), data.join("xcrun_db.half"));
	if found.exists() {
		return;
	}
	for tool in ["git", "cc", "clang", "make", "python3"] {
		_ = Command::new("/usr/bin/xcrun")
			.args(["--find", tool])
			.env("xcrun_db", &half)
			.stdin(Stdio::null())
			.stdout(Stdio::null())
			.stderr(Stdio::null())
			.apart()
			.status();
	}
	// Without it, each task finds its own.
	_ = fs::rename(half, found);
}

/// A copy for the task. What the task writes never comes back, because it says what programs to run.
#[cfg(target_os = "macos")]
pub(super) fn give_tools(folders: &Folders, private: &Path) {
	give_tools_from(&folders.data, private);
}

#[cfg(target_os = "macos")]
pub(super) fn give_tools_from(data: &Path, private: &Path) {
	let own = private.join(TOOLS);
	// A link that leads nowhere is there too, and nothing is written through it.
	if own.symlink_metadata().is_err() {
		_ = fs::copy(data.join(TOOLS), own);
	}
}

/// Finds the agent, and brings what it needs to work with Astreo.
pub(crate) fn bring(job: &Job) -> Result<Brought, Halt> {
	let installed = agent::find(job.agent).map_err(Halt::Agent)?;
	let adapter = agent::prepare(&installed, &job.folders.data).map_err(Halt::Adapter)?;
	Ok(Box::new(move |wall| {
		let mut command = wall.command(adapter.program(), [""; 0])?;
		adapter.fill(&mut command);
		Ok(command)
	}))
}

/// What every task has inside: its copy, its home, the account of its agent and how its shells begin.
/// Who only looks has no keys nor the name of the person, and its copy no branch to take care of.
pub(super) fn wall(job: &Job, account: &Path) -> Result<Wall, Halt> {
	for folder in [&*job.folders.private, account, &job.folders.scripts] {
		private_folder(folder).map_err(|error| Halt::Wall(error.into()))?;
	}
	shell::write(&job.folders.shells).map_err(|error| Halt::Wall(error.into()))?;
	let mut wall = Wall::new(&job.copy.root, &job.folders.private);
	wall.writable = vec![account.to_owned()];
	wall.readable = vec![job.folders.shells.clone(), job.folders.scripts.clone()];
	wall.path = agent::person_path();
	if let Some(objects) = &job.objects {
		wall.readable.push(objects.clone());
		return Ok(wall);
	}
	wall.branch = Some(job.copy.branch.clone());
	if job.others {
		wall.who = Who::Reader;
		// How its agent reaches the tool that runs things in the other box.
		let door = Door::program().map_err(|error| Halt::Wall(error.into()))?;
		wall.readable.push(door);
		return Ok(wall);
	}
	wall.keys = job.keys.clone().map(|keys| keys as _);
	wall.environment = signs_as(&job.copy.root);
	Ok(wall)
}

/// Who signs the commits made inside, as the person does in that folder.
pub(super) fn signs_as(folder: &Path) -> Vec<(OsString, OsString)> {
	let Some((name, email)) = crate::git::identity(folder) else {
		return Vec::new();
	};
	[
		("GIT_AUTHOR_NAME", &name),
		("GIT_AUTHOR_EMAIL", &email),
		("GIT_COMMITTER_NAME", &name),
		("GIT_COMMITTER_EMAIL", &email),
	]
	.map(|(variable, value)| (variable.into(), value.into()))
	.into()
}

pub(crate) fn private_folder(folder: &Path) -> io::Result<()> {
	fs::DirBuilder::new()
		.recursive(true)
		.mode(0o700)
		.create(folder)
}

impl Agent {
	/// What it has to reach to work.
	pub(crate) fn hosts(self) -> &'static [&'static str] {
		match self {
			Agent::Codex => &["chatgpt.com", "api.openai.com", "auth.openai.com"],
			_ => &["api.anthropic.com", "platform.claude.com"],
		}
	}
}

/// What an agent has to reach to work, and where the libraries of each language come from.
fn hosts(agent: Agent) -> Vec<HostRule> {
	let mut hosts = own_hosts(agent);
	hosts.extend(libraries());
	hosts
}

/// What an agent has to reach to think.
pub(crate) fn own_hosts(agent: Agent) -> Vec<HostRule> {
	rules(agent.hosts())
}

pub(crate) fn libraries() -> Vec<HostRule> {
	rules(&[
		"registry.npmjs.org",
		"registry.yarnpkg.com",
		"repo.yarnpkg.com",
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
	])
}

fn rules(hosts: &[&str]) -> Vec<HostRule> {
	hosts
		.iter()
		.map(|host| host.parse().expect("they are names of hosts"))
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A project with a task, and the folder of Astreo beside it.
	fn job(folder: &Path, agent: Agent) -> Job {
		let (project, data) = (folder.join("shop"), folder.join("data"));
		fs::create_dir(&project).unwrap();
		for arguments in [
			&["init", "-q", "-b", "main"][..],
			&["config", "user.name", "Ada"],
			&["config", "user.email", "ada@example.com"],
			&["commit", "-q", "--allow-empty", "-m", "start"],
		] {
			let mut git = Command::new("git");
			let done = git.arg("-C").arg(&project).args(arguments).status();
			assert!(done.unwrap().success());
		}
		let folders = Folders::new(data, TaskId(1));
		Job {
			agent,
			copy: copy(&project, &folders.copies, "Cart", Start::CheckedOut, None).unwrap(),
			folders,
			keys: None,
			others: false,
			packages: vec!["registry.npmjs.org".parse().unwrap()],
			objects: None,
		}
	}

	/// What the shell says behind that wall.
	fn says(wall: &Enclosure, script: &str, about: &[PathBuf]) -> String {
		let mut command = wall.command("/bin/sh", ["-c", script, "sh"]).unwrap();
		let output = command.args(about).output().unwrap();
		String::from_utf8(output.stdout).unwrap()
	}

	/// Tries to write in each one, and says in which it could.
	const WRITES: &str = r#"for it; do
		if [ -d "$it" ]; then it=$it/new; fi
		if (echo x >> "$it") 2>/dev/null; then echo "$it"; fi
	done"#;

	#[test]
	fn an_agent_does_not_change_the_settings_it_obeys() {
		for agent in [Agent::Claude, Agent::Codex] {
			for others in [false, true] {
				let folder = tempfile::tempdir().unwrap();
				let mut job = job(folder.path(), agent);
				job.others = others;
				let walls = raise(&job).unwrap();
				let account = Account::of(agent, &job.folders.data);
				let sealed = account.settle().unwrap();
				assert!(sealed.len() > 5);
				assert_eq!(says(&walls.agent, WRITES, &sealed), "");
				// What is not one of those it writes, where its variable says.
				let (name, _) = account.variable();
				let signs_in = format!(r#"echo signed > "${name}/sign-in"; cat "${name}/sign-in""#);
				assert_eq!(says(&walls.agent, &signs_in, &[]), "signed\n");
				if others {
					let reads = r#"cat "$1""#;
					let sign_in = [account.folder.join("sign-in")];
					assert_eq!(says(&walls.code, reads, &sign_in), "");
				}
			}
		}
	}

	#[test]
	fn who_has_what_others_wrote_at_hand_reaches_only_its_own_company() {
		let folder = tempfile::tempdir().unwrap();
		let mut job = job(folder.path(), Agent::Claude);
		let own = own_hosts(job.agent);
		let hosts = |job: &Job| {
			let walls = raise(job).unwrap();
			(walls.agent.hosts(), walls.code.hosts())
		};

		let all = [own.clone(), libraries()].concat();
		assert_eq!(hosts(&job), (all.clone(), all));
		job.others = true;
		assert_eq!(hosts(&job), (own.clone(), job.packages.clone()));
		// An agent that only looks.
		job.objects = Some(folder.path().join("shop/.git/objects"));
		for others in [true, false] {
			job.others = others;
			assert_eq!(hosts(&job), (own.clone(), own.clone()));
		}
	}
}
