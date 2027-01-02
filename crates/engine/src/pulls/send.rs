//! What the person asks for with one press. All of it happens outside the engine's thread, and
//! from outside the wall.

use std::{
	path::{Path, PathBuf},
	time::Duration,
};

use super::{PullStep, Record, Trouble, words};
use crate::{
	Conversation, GitError, Need, ProjectId, Repository, StoreError, TaskId, TaskState, WorkCopy,
	engine::{Back, State},
	forge::{self, GitHub, NewPullRequest},
	git,
	git::run::Git,
	limits::{Act, Attempt, Harness, Place, secret},
	project::cli::run,
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(120);

/// All that sending needs, taken from the engine before it goes to a thread.
struct Job {
	task: TaskId,
	project: PathBuf,
	data: PathBuf,
	copy: WorkCopy,
	title: String,
	conversation: std::sync::Arc<Conversation>,
	record: Option<Record>,
	github: GitHub,
	of: ProjectId,
	harness: Result<Harness, StoreError>,
	back: Back,
}

impl State {
	pub(crate) fn send_pull(&mut self, task: TaskId) {
		self.start_sending(task, false);
	}

	/// The same without the person, who let it be done. False while it is not known whether there is
	/// something to send, which is found out. One that they merged or closed is over.
	pub(crate) fn send_alone(&mut self, task: TaskId) -> bool {
		let held = self.pulls.of.get(&task);
		let known = held.and_then(|held| Some((held.record.as_ref()?.is_open(), held.view.unsent)));
		match known {
			Some((false, _)) => true,
			Some((true, false)) => !self.look_for_unsent(task),
			Some((true, true)) | None => {
				self.start_sending(task, true);
				true
			}
		}
	}

	fn start_sending(&mut self, task: TaskId, alone: bool) {
		let held = self.pulls.of.get(&task);
		if held.is_some_and(|held| held.view.step.is_some()) {
			return;
		}
		let record = held.and_then(|held| held.record.clone());
		self.load_conversation(task);
		// While the agent works the copy is half done.
		let Some(at) = self.resting_copy(task) else {
			return;
		};
		let Some((title, of)) = self
			.data
			.world
			.task(task)
			.map(|task| (task.title.clone(), task.project))
		else {
			return;
		};
		let job = Job {
			task,
			project: at.project,
			data: at.data,
			copy: at.copy,
			title,
			conversation: self
				.data
				.conversations
				.get(&task)
				.cloned()
				.unwrap_or_default(),
			record,
			github: self.pulls.github.clone(),
			of,
			harness: self.harness(of),
			back: self.back(),
		};
		self.change_pull(task, |pull| {
			pull.step = Some(PullStep::Committing);
			pull.trouble = None;
		});
		self.work(
			"send",
			move || send(&job),
			move |state, done| match done {
				// Not every project has where to open one, and nobody asked for this one.
				Err(Trouble::Forge(
					forge::Error::NoRemote
					| forge::Error::NoGit
					| forge::Error::NotGitHub { .. }
					| forge::Error::NothingToOpen,
				)) if alone => state.change_pull(task, |pull| pull.step = None),
				done => state.sent(task, done),
			},
		);
	}

	fn sent(&mut self, task: TaskId, done: Result<Record, Trouble>) {
		let record = match done {
			Ok(record) => record,
			Err(trouble) => {
				return self.change_pull(task, |pull| {
					pull.step = None;
					pull.trouble = Some(trouble);
				});
			}
		};
		let number = record.number;
		let url = record.url.clone();
		self.keep_record(task, record);
		self.change_pull(task, |pull| {
			pull.step = None;
			pull.unsent = false;
			pull.unread = None;
			// What was read is of the commits there were before.
			pull.opened = Some(super::Opened {
				number,
				url,
				state: forge::State::Open,
				read: None,
			});
		});
		self.take_pull_state(task);
		if self.data.world.task(task).is_some() {
			self.follow_pull(task);
		}
		self.look_for_unsent(task);
	}

	/// The task was sent: unless its agent works or asks, its pull request says how it is.
	fn take_pull_state(&mut self, task: TaskId) {
		let free = self.data.world.task(task).is_some_and(|task| {
			!matches!(
				task.state,
				TaskState::Working { .. }
					| TaskState::Waiting(
						Need::Plan | Need::Answer | Need::Review { question: true }
					)
			)
		});
		if let Some(state) = self.pull_says(task).filter(|_| free) {
			self.set_state(task, state);
		}
	}

	pub(crate) fn mend_pull(&mut self, task: TaskId, text: String) {
		if self
			.pulls
			.of
			.get(&task)
			.is_some_and(|held| held.view.step.is_some())
		{
			return;
		}
		let Some(at) = self.resting_copy(task) else {
			// An agent at work takes it as one more message.
			return self.say(task, text.into());
		};
		let base = self.pulls.of.get(&task).and_then(|held| {
			let read = held.view.opened.as_ref()?.read.as_ref()?;
			Some(read.base.clone())
		});
		self.change_pull(task, |pull| {
			pull.step = Some(PullStep::Fetching);
			pull.trouble = None;
		});
		let github = self.pulls.github.clone();
		self.work(
			"fetch",
			// The agent has no way to GitHub from behind its wall.
			move || fetch(&github, &at.copy, base.as_deref()),
			move |state, ()| {
				state.change_pull(task, |pull| pull.step = None);
				state.say(task, text.into());
			},
		);
	}

	/// Finds out whether the copy has something that the pull request does not, and then follows
	/// it if nothing does yet. False when there is nothing to look at.
	pub(crate) fn look_for_unsent(&mut self, task: TaskId) -> bool {
		let Some(held) = self.pulls.of.get_mut(&task) else {
			return false;
		};
		let Some(sent) = held.record.as_ref().map(|record| record.sent.clone()) else {
			return false;
		};
		if let Some(again) = &mut held.looking {
			*again = true;
			return true;
		}
		let Some(at) = self.copy_at(task) else {
			return false;
		};
		if let Some(held) = self.pulls.of.get_mut(&task) {
			held.looking = Some(false);
		}
		self.work(
			"unsent",
			move || {
				let repository = Repository::open(&at.project, &at.data.join("copies"))?;
				let state = repository.state(&at.copy)?;
				Ok::<_, GitError>(state.files > 0 || state.head != sent)
			},
			move |state, unsent| {
				let again = state
					.pulls
					.of
					.get_mut(&task)
					.and_then(|held| held.looking.take());
				// A copy that can't be looked at has nothing to send.
				let unsent = unsent.unwrap_or(false);
				state.change_pull(task, |pull| pull.unsent = unsent);
				state.follow_pull_state(task);
				if again != Some(true) {
					state.found_unsent(task, unsent);
				}
				// A task whose copy was not looked at yet must not close by itself.
				let unwatched = state
					.pulls
					.of
					.get(&task)
					.is_some_and(|held| held.watch.is_none());
				if again == Some(true) {
					state.look_for_unsent(task);
				} else if unwatched && state.data.world.task(task).is_some() {
					state.follow_pull(task);
				}
			},
		);
		true
	}
}

fn send(job: &Job) -> Result<Record, Trouble> {
	let step = |step| {
		let task = job.task;
		job.back.apply(move |state| {
			state.change_pull(task, |pull| pull.step = Some(step));
		});
	};
	let repository =
		Repository::open(&job.project, &job.data.join("copies")).map_err(Trouble::Git)?;
	let branch = &job.copy.branch;
	let state = repository.state(&job.copy).map_err(Trouble::Git)?;
	// The agent may have left the copy on another branch, or on none.
	if state.branch.as_ref() != Some(branch) {
		return Err(Trouble::Forge(forge::Error::NotABranch));
	}
	let written = words::write(
		&job.title,
		&job.conversation,
		&job.data.join("tasks").join(job.task.0.to_string()),
		&job.copy.folder,
	);
	if state.files > 0 {
		if git::identity(&job.copy.folder).is_none() {
			return Err(Trouble::Git(GitError::NoIdentity));
		}
		// Before it is in a commit, where it is harder to take away.
		let text = repository.additions(&job.copy).map_err(Trouble::Git)?;
		stay_secret(job, text)?;
		repository
			.commit_all(&job.copy, &written.title)
			.map_err(Trouble::Git)?;
	}
	let head = repository.state(&job.copy).map_err(Trouble::Git)?.head;

	stay_secret(job, repository.leaving(&job.copy).map_err(Trouble::Git)?)?;

	step(PullStep::Pushing);
	let github = &job.github;
	let folder = &job.copy.folder;
	let found = github
		.repository(folder, Some(branch))
		.map_err(Trouble::Forge)?;
	let started_from = job.copy.onto.as_deref().map(short_name);
	github
		.push(folder, &found, branch, started_from.as_slice())
		.map_err(Trouble::Forge)?;

	step(PullStep::Opening);
	let record = |owner: &str, name: &str, number, url: &str| Record {
		owner: owner.to_owned(),
		name: name.to_owned(),
		number,
		url: url.to_owned(),
		branch: branch.clone(),
		sent: head.clone(),
		merged: None,
		closed: false,
		waits: false,
		closed_task: false,
	};
	if let Some(known) = &job.record
		&& known.is_open()
		&& known.branch == *branch
	{
		return Ok(Record {
			sent: head.clone(),
			..known.clone()
		});
	}
	let opened = match github.find(&found, branch).map_err(Trouble::Forge)? {
		Some(opened) if opened.open => opened,
		_ => github
			.open(
				&found,
				&NewPullRequest {
					branch: branch.clone(),
					title: written.title.clone(),
					body: written.body.clone(),
					draft: false,
					base: None,
				},
			)
			.map_err(Trouble::Forge)?,
	};
	Ok(record(
		&found.base.owner,
		&found.base.name,
		opened.number,
		&opened.url,
	))
}

/// Stops what the limits of the person do not let out.
fn stay_secret(job: &Job, files: Vec<(String, String)>) -> Result<(), Trouble> {
	let place = Place {
		project: job.of,
		copy: job.copy.root.clone(),
		folder: job.copy.folder.clone(),
		home: PathBuf::new(),
		writable: Vec::new(),
		branch: Some(job.copy.branch.clone()),
		protected: Vec::new(),
	};
	for (file, text) in files {
		let goes = match &job.harness {
			Ok(harness) => !matches!(
				harness.judge(&place, &Attempt::Say(text)).act(),
				Some(Act::Stop | Act::Ask)
			),
			// Nobody knows what the person said of it.
			Err(_) => secret::find(&text).is_empty(),
		};
		if !goes {
			return Err(Trouble::Secret { file });
		}
	}
	Ok(())
}

/// The name of a branch, however it is written.
fn short_name(reference: &str) -> &str {
	let reference = reference.strip_prefix("refs/heads/").unwrap_or(reference);
	reference
		.strip_prefix("refs/remotes/")
		.and_then(|rest| rest.split_once('/'))
		.map_or(reference, |(_, name)| name)
}

/// Brings the branch of the task and the one it goes into. What can't be brought is left for the
/// agent to find out.
fn fetch(github: &GitHub, copy: &WorkCopy, base: Option<&str>) {
	let Ok(repository) = github.repository(&copy.folder, Some(&copy.branch)) else {
		return;
	};
	for branch in base.into_iter().chain([copy.branch.as_str()]) {
		fetch_branch(&copy.folder, &repository.remote, branch);
	}
}

fn fetch_branch(folder: &Path, remote: &str, branch: &str) {
	let command = Git::going_out(folder).command([
		"fetch",
		"--no-tags",
		"--no-recurse-submodules",
		"--end-of-options",
		remote,
		branch,
	]);
	if let Ok(command) = command {
		run(command, None, FETCH_TIMEOUT).ok();
	}
}
