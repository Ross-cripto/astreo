//! What the person asks for with one press. All of it happens outside the engine's thread, and
//! from outside the wall.

use std::{
	path::{Path, PathBuf},
	time::{Duration, SystemTime},
};

use super::{PullStep, Record, Trouble, words};
use crate::{
	Conversation, GitError, Need, ProjectId, Repository, StoreError, TaskId, TaskState, Ticks,
	WorkCopy,
	agents::proof::files_of,
	computer::run,
	engine::{Back, State},
	forge::{self, GitHub, NewPullRequest},
	git,
	git::run::Git,
	limits::{Act, Attempt, Harness, Place, secret},
	others,
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(120);

/// All that sending needs, taken from the engine before it goes to a thread.
pub(super) struct Job {
	pub task: TaskId,
	pub project: PathBuf,
	data: PathBuf,
	pub copy: WorkCopy,
	pub title: String,
	pub conversation: std::sync::Arc<Conversation>,
	pub record: Option<Record>,
	/// Of when is the last comment that waits for an answer.
	pub seen: Option<SystemTime>,
	pub github: GitHub,
	of: ProjectId,
	harness: Result<Harness, StoreError>,
	back: Back,
}

impl Job {
	pub fn repository(&self) -> Result<Repository, GitError> {
		Repository::open(&self.project, &self.data.join("copies"))
	}

	/// Where the agent hands things in.
	pub fn private(&self) -> PathBuf {
		self.data.join("tasks").join(self.task.0.to_string())
	}

	pub fn step(&self, step: PullStep) {
		let task = self.task;
		self.back.apply(move |state| {
			state.change_pull(task, |pull| pull.step = Some(step));
		});
	}
}

impl State {
	/// None while its agent works, when the copy is half done.
	pub(super) fn pull_job(&mut self, task: TaskId) -> Option<Job> {
		let held = self.pulls.of.get(&task);
		let record = held.and_then(|held| held.record.clone());
		let read = held.and_then(|held| held.view.opened.as_ref()?.read.clone());
		let seen = read.and_then(|read| read.to_answer.iter().filter_map(|it| it.at).max());
		self.load_conversation(task);
		let at = self.resting_copy(task)?;
		let known = self.data.world.task(task)?;
		let (title, of) = (known.title.clone(), known.project);
		Some(Job {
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
			seen,
			github: self.pulls.github.clone(),
			of,
			harness: self.harness(of),
			back: self.back(),
		})
	}

	pub(crate) fn send_pull(&mut self, task: TaskId) {
		self.start_sending(task, None);
	}

	/// The same without the person, who let it be done. False while it is not known whether there is
	/// something to send, which is found out. One that they merged or closed is over. Nothing goes if
	/// the files are not those of `looked`, which are the ones that were looked at.
	pub(crate) fn send_alone(&mut self, task: TaskId, looked: Vec<(String, u64)>) -> bool {
		if self.is_of_others(task) {
			// Nothing is sent there without a yes to what it is, whatever the settings say.
			return true;
		}
		let held = self.pulls.of.get(&task);
		let known = held.and_then(|held| Some((held.record.as_ref()?.is_open(), held.view.unsent)));
		match known {
			Some((false, _)) => true,
			Some((true, false)) => !self.look_for_unsent(task),
			Some((true, true)) | None => {
				self.start_sending(task, Some(looked));
				true
			}
		}
	}

	/// With `looked`, by itself.
	fn start_sending(&mut self, task: TaskId, looked: Option<Vec<(String, u64)>>) {
		let held = self.pulls.of.get(&task);
		if held.is_some_and(|held| held.view.step.is_some()) {
			return;
		}
		let Some(job) = self.pull_job(task) else {
			return;
		};
		if self.is_of_others(task) {
			match self.theirs_of(task).cloned() {
				Some(theirs) => self.offer_pull(job, theirs),
				// Without knowing whose it is there is nowhere to send it.
				None => self.change_pull(task, |pull| {
					pull.trouble = Some(Trouble::Forge(forge::Error::NoRemote));
				}),
			}
			return;
		}
		self.change_pull(task, |pull| {
			pull.step = Some(PullStep::Committing);
			pull.trouble = None;
		});
		let alone = looked.is_some();
		self.work_or(
			"send",
			move || match looked {
				// Something else has changed it, and is for the person.
				Some(looked) if files_now(&job)? != looked => {
					Err(Trouble::Forge(forge::Error::NothingToOpen))
				}
				_ => send(&job),
			},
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
			move |state| state.change_pull(task, |pull| pull.step = None),
		);
	}

	pub(super) fn sent(&mut self, task: TaskId, done: Result<Record, Trouble>) {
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
		self.note_commits(task);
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
		if let Some(held) = self.pulls.of.get_mut(&task)
			&& held.view.step.is_some()
		{
			held.to_mend = Some(text);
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
		let of_others = self.is_of_others(task);
		let theirs = (self.theirs_of(task)).map(|theirs| theirs.default_branch.clone());
		let collides = self.pulls.of.get(&task).is_some_and(|held| {
			let read = held.view.opened.as_ref().and_then(|it| it.read.as_ref());
			read.is_some_and(|read| read.merging == forge::Merging::Conflicts)
		});
		self.work_or(
			"fetch",
			// The agent has no way to GitHub from behind its wall.
			move || match theirs {
				// Nor can it merge there, so what is new is put in its files.
				Some(branch) if collides => {
					others::refresh(&at.project, &branch);
					_ = Repository::open(&at.project, &at.data.join("copies"))
						.and_then(|repository| repository.catch_up(&at.copy, &branch));
				}
				Some(_) => {}
				None if of_others => {}
				None => fetch(&github, &at.project, &at.copy, base.as_deref()),
			},
			move |state, ()| {
				state.change_pull(task, |pull| pull.step = None);
				state.say(task, text.into());
			},
			move |state| state.change_pull(task, |pull| pull.step = None),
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
		let of_others = self.is_of_others(task);
		self.work_or(
			"unsent",
			move || {
				let repository = Repository::open(&at.project, &at.data.join("copies"))?;
				if of_others {
					// Its commits are made only to be sent, and the copy does not have them.
					return repository.has_unsent(&at.copy);
				}
				let state = repository.state(&at.copy)?;
				Ok::<_, GitError>(state.files > 0 || state.head != sent)
			},
			move |state, unsent| {
				let again = state
					.pulls
					.of
					.get_mut(&task)
					.and_then(|held| held.looking.take());
				// Of a copy that could not be looked at, what was known is still what is known.
				if let Ok(unsent) = unsent {
					state.change_pull(task, |pull| pull.unsent = unsent);
				}
				state.follow_pull_state(task);
				if again != Some(true)
					&& let Ok(unsent) = unsent
				{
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
			move |state| {
				if let Some(held) = state.pulls.of.get_mut(&task) {
					held.looking = None;
				}
			},
		);
		true
	}
}

fn files_now(job: &Job) -> Result<Vec<(String, u64)>, Trouble> {
	let repository = job.repository().map_err(Trouble::Git)?;
	let changes = repository.changes(&job.copy, &Ticks::new());
	Ok(files_of(&changes.map_err(Trouble::Git)?))
}

fn send(job: &Job) -> Result<Record, Trouble> {
	let repository = job.repository().map_err(Trouble::Git)?;
	let branch = &job.copy.branch;
	let state = repository.state(&job.copy).map_err(Trouble::Git)?;
	// The agent may have left the copy on another branch, or on none.
	if state.branch.as_ref() != Some(branch) {
		return Err(Trouble::Forge(forge::Error::NotABranch));
	}
	let written = words::write(
		&job.title,
		&job.conversation,
		&job.private(),
		&job.copy.folder,
	);
	let mut head = state.head;
	if state.files > 0 {
		if git::identity(&job.copy.folder).is_none() {
			return Err(Trouble::Git(GitError::NoIdentity));
		}
		// Before it is in a commit, where it is harder to take away.
		let text = repository.additions(&job.copy).map_err(Trouble::Git)?;
		stay_secret(job, &text)?;
		let made = repository.commit_all(&job.copy, &written.title);
		head = made.map_err(Trouble::Git)?.unwrap_or(head);
	}

	job.step(PullStep::Pushing);
	let github = &job.github;
	let folder = &job.copy.folder;
	let found = github
		.repository(folder, Some(branch))
		.map_err(Trouble::Forge)?;
	let leaves = repository.leaving(&head, &found.remote);
	stay_secret(job, &leaves.map_err(Trouble::Git)?)?;
	let started_from = job.copy.onto.as_deref().map(short_name);
	github
		.push(folder, &found, branch, &head, started_from.as_slice())
		.map_err(Trouble::Forge)?;

	job.step(PullStep::Opening);
	if let Some(known) = &job.record
		&& known.branch == *branch
		&& takes_more(github, known)?
	{
		return Ok(Record {
			sent: head,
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
	Ok(Record::new(&found.base, opened, branch, head))
}

/// Whether what is sent now would be seen there. It can have been merged since it was last looked at.
pub(super) fn takes_more(github: &GitHub, known: &Record) -> Result<bool, Trouble> {
	if !known.is_open() {
		return Ok(false);
	}
	let there = github.pull_request(&known.slug(), known.number);
	let state = there.map_err(Trouble::Forge)?.state;
	Ok(matches!(state, forge::State::Open | forge::State::Draft))
}

/// Stops what the limits of the person do not let out.
pub(super) fn stay_secret(job: &Job, files: &[(String, String)]) -> Result<(), Trouble> {
	let place = Place {
		project: job.of,
		copy: job.copy.root.clone(),
		folder: job.copy.folder.clone(),
		home: PathBuf::new(),
		writable: Vec::new(),
		branch: Some(job.copy.branch.clone()),
		protected: Vec::new(),
	};
	match with_secret(&job.harness, &place, files) {
		Some(file) => Err(Trouble::Secret { file: file.into() }),
		None => Ok(()),
	}
}

/// The first file with something that the limits of a project do not let out.
pub(crate) fn with_secret<'a>(
	harness: &Result<Harness, StoreError>,
	place: &Place,
	files: &'a [(String, String)],
) -> Option<&'a str> {
	let goes = |text: &String| {
		match harness {
			Ok(harness) => !matches!(
				harness.judge(place, &Attempt::Say(text.clone())).act(),
				Some(Act::Stop | Act::Ask)
			),
			// Nobody knows what the person said of it.
			Err(_) => secret::find(text).is_empty(),
		}
	};
	let secret = (files.iter()).find(|(file, text)| !goes(text) || !goes(file));
	secret.map(|(file, _)| file.as_str())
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
fn fetch(github: &GitHub, project: &Path, copy: &WorkCopy, base: Option<&str>) {
	let Ok(repository) = github.repository(&copy.folder, Some(&copy.branch)) else {
		return;
	};
	for branch in base.into_iter().chain([copy.branch.as_str()]) {
		fetch_branch(project, &repository.remote, branch);
	}
}

fn fetch_branch(folder: &Path, remote: &str, branch: &str) {
	let command = Git::going_out(folder).command([
		"fetch",
		"--no-write-fetch-head",
		"--no-tags",
		"--no-recurse-submodules",
		"--end-of-options",
		remote,
		branch,
	]);
	if let Ok(mut command) = command {
		run(&mut command, None, FETCH_TIMEOUT).ok();
	}
}
