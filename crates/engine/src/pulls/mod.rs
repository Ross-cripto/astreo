//! The way from a task to its pull request: commit, push and open it with one press, and then
//! follow it until it is merged.
//!
//! Merging is always the person's. Nothing here does it.

mod follow;
mod offer;
mod send;
#[cfg(test)]
mod tests;
mod words;

use std::{
	collections::HashMap,
	sync::{Arc, mpsc::Sender},
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub use offer::Offer;
pub(crate) use send::with_secret;
pub(crate) use words::how_to_tell_others;

use crate::{
	GitError, Need, TaskId, TaskState, Update,
	engine::State,
	forge::{self, Decision, Merging, PullRequest, Slug, Verdict},
	others::OfferId,
};

/// What the window asks about the pull request of a task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PullCommand {
	/// Commit what is not committed, push the branch and open the pull request if there is none. In a
	/// project of others nothing of that is done: it tells what would leave, in [`Pull::offer`].
	Send(TaskId),
	/// The yes of the person to an offer, with the words that they have in front. Only they can say it.
	SendOffer {
		task: TaskId,
		offer: OfferId,
		title: String,
		body: String,
	},
	/// Their no.
	LeaveOffer(TaskId),
	/// Look at it again now, as after something that was in the way.
	Refresh(TaskId),
	/// Bring what the server has and say `text` to the agent.
	Mend { task: TaskId, text: String },
}

/// The pull request of a task, and what is being done about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pull {
	pub opened: Option<Opened>,
	pub step: Option<PullStep>,
	/// Why the last thing the person asked for was not done.
	pub trouble: Option<Trouble>,
	/// Why it could not be looked at. What is known of it is from before.
	pub unread: Option<forge::Error>,
	/// The copy has changes that are not in it.
	pub unsent: bool,
	/// What would leave to a project of others, until the person says.
	pub offer: Option<Arc<Offer>>,
	/// When its task, once merged, closes by itself. Not for one the person brought back.
	#[serde(default)]
	pub closes: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opened {
	pub number: u64,
	pub url: String,
	pub state: forge::State,
	/// As GitHub last told it. None until it does.
	pub read: Option<Arc<PullRequest>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PullStep {
	/// Finding out what would leave, in a project of others.
	Preparing,
	/// Making the copy of the project in the account of the person.
	Copying,
	Committing,
	Pushing,
	Opening,
	/// Bringing what the server has, before the agent is told.
	Fetching,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trouble {
	Forge(forge::Error),
	Git(GitError),
	/// A key or a password would go out in `file`. Nothing was sent.
	Secret {
		file: String,
	},
	/// The folder of the person goes in `file`, with their name. Nothing was sent.
	Private {
		file: String,
	},
	/// The project of others does not take changes any more.
	Closed,
	/// What would leave is not what the person was told, so nothing did. There is another offer.
	Changed,
}

/// What there is in a pull request that somebody has to do something about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waits {
	/// Checks that ended badly.
	pub failing: usize,
	pub changes_requested: bool,
	pub conflicts: bool,
	/// Comments that nobody answered.
	pub comments: usize,
	/// Approved and clean: only merging it is left.
	pub mergeable: bool,
}

impl Waits {
	pub fn of(pull: &PullRequest) -> Self {
		use forge::CheckState::{Cancelled, Failed, Pending, Running};
		let open = matches!(pull.state, forge::State::Open);
		if !open && !matches!(pull.state, forge::State::Draft) {
			return Self::default();
		}
		let states = || pull.checks.iter().map(|check| check.state);
		let failing = states()
			.filter(|state| matches!(state, Failed | Cancelled))
			.count();
		let changes_requested = pull.decision == Some(Decision::ChangesRequested)
			|| pull
				.reviews
				.iter()
				.any(|review| review.verdict == Verdict::ChangesRequested);
		Self {
			failing,
			changes_requested,
			conflicts: pull.merging == Merging::Conflicts,
			comments: pull.to_answer.len(),
			mergeable: open
				&& failing == 0
				&& !changes_requested
				&& pull.merging == Merging::Clean
				&& pull.decision == Some(Decision::Approved)
				&& !states().any(|state| matches!(state, Pending | Running)),
		}
	}

	/// The agent can do something about it.
	pub fn for_agent(&self) -> bool {
		self.failing > 0 || self.changes_requested || self.conflicts || self.comments > 0
	}

	pub fn for_person(&self) -> bool {
		self.for_agent() || self.mergeable
	}
}

/// What of a pull request is kept in the database.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Record {
	owner: String,
	name: String,
	number: u64,
	url: String,
	branch: String,
	/// The commit that was last pushed.
	sent: String,
	/// When it was merged, in seconds.
	merged: Option<u64>,
	closed: bool,
	/// It waits for the person.
	waits: bool,
	/// The task already closed by itself, which it does only once.
	closed_task: bool,
	/// Of when is the last comment that the person had seen when they sent something to a project of
	/// others, in seconds. That one and the ones before have their answer.
	#[serde(default)]
	answered: Option<u64>,
}

impl Record {
	fn new(to: &Slug, opened: forge::Found, branch: &str, sent: String) -> Self {
		Self {
			owner: to.owner.clone(),
			name: to.name.clone(),
			number: opened.number,
			url: opened.url,
			branch: branch.to_owned(),
			sent,
			merged: None,
			closed: false,
			waits: false,
			closed_task: false,
			answered: None,
		}
	}

	fn slug(&self) -> Slug {
		Slug {
			owner: self.owner.clone(),
			name: self.name.clone(),
		}
	}

	fn merged_at(&self) -> Option<SystemTime> {
		self.merged.and_then(date)
	}

	fn state(&self) -> forge::State {
		match self.merged_at() {
			Some(at) => forge::State::Merged { at },
			None if self.closed => forge::State::Closed,
			None => forge::State::Open,
		}
	}

	/// It can still get more commits.
	fn is_open(&self) -> bool {
		self.merged.is_none() && !self.closed
	}
}

/// The date of some seconds that come from outside. None past the year 9999: days are added to a
/// date after, which must still fit.
fn date(seconds: u64) -> Option<SystemTime> {
	(seconds < 253_402_300_800).then(|| UNIX_EPOCH + Duration::from_secs(seconds))
}

#[derive(Default)]
struct Held {
	view: Arc<Pull>,
	record: Option<Record>,
	/// What follows it, or waits to close its task, ends when this is gone.
	watch: Option<Sender<()>>,
	/// The copy is being looked at, and whether it has to be looked at again after.
	looking: Option<bool>,
	/// What the person asked its agent to mend while something else was being done.
	to_mend: Option<String>,
}

#[derive(Default)]
pub(crate) struct Pulls {
	pub(crate) github: forge::GitHub,
	of: HashMap<TaskId, Held>,
}

impl Pulls {
	pub(crate) fn pull(&self, task: TaskId) -> Option<&Pull> {
		self.of.get(&task).map(|held| &*held.view)
	}
}

impl State {
	pub(crate) fn pull_command(&mut self, command: PullCommand) {
		match command {
			PullCommand::Send(task) => self.send_pull(task),
			PullCommand::SendOffer {
				task,
				offer,
				title,
				body,
			} => self.send_offer(task, offer, &title, &body),
			PullCommand::LeaveOffer(task) => self.leave_offer(task),
			PullCommand::Refresh(task) => self.refresh_pull(task),
			PullCommand::Mend { task, text } => self.mend_pull(task, text),
		}
	}

	/// Brings the pull requests there were, and follows again those that were not merged.
	pub(crate) fn load_pulls(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let kept = store
			.db()
			.prepare("SELECT task, record FROM pulls")
			.and_then(|mut rows| {
				rows.query_map([], |row| {
					Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
				})?
				.collect::<Result<Vec<_>, _>>()
			});
		let kept = match kept {
			Ok(kept) => kept,
			Err(error) => return self.tell(Update::Failed(crate::StoreError::from(error).into())),
		};
		for (task, record) in kept {
			// One that can't be read was written by something else, and there is nothing to follow.
			let Ok(record) = serde_json::from_str(&record) else {
				continue;
			};
			let task = TaskId(task);
			self.hold(task, record);
			if self.data.world.task(task).is_some() && !self.look_for_unsent(task) {
				self.follow_pull(task);
			}
		}
	}

	fn hold(&mut self, task: TaskId, record: Record) {
		let held = self.pulls.of.entry(task).or_default();
		let view = Arc::make_mut(&mut held.view);
		view.opened = Some(Opened {
			number: record.number,
			url: record.url.clone(),
			state: record.state(),
			read: None,
		});
		held.record = Some(record);
	}

	pub(crate) fn tell_pulls(&self) {
		for (task, held) in &self.pulls.of {
			self.tell(Update::Pull(*task, held.view.clone()));
		}
	}

	/// The task is on screen.
	pub(crate) fn show_pull(&mut self, task: TaskId) {
		if let Some(held) = self.pulls.of.get(&task) {
			self.tell(Update::Pull(task, held.view.clone()));
			let is_closed = (held.record.as_ref()).is_some_and(|record| record.closed);
			let looks = || (held.watch.as_ref()).is_some_and(|watch| watch.send(()).is_ok());
			if is_closed && !looks() {
				// Nobody looks at a closed one again and again, and it may be open now.
				self.follow_pull(task);
			}
			self.look_for_unsent(task);
		}
	}

	/// The task is gone for good.
	pub(crate) fn forget_pull(&mut self, task: TaskId) {
		self.pulls.of.remove(&task);
	}

	/// The task is closed or gone: nothing follows its pull request.
	pub(crate) fn leave_pull(&mut self, task: TaskId) {
		if let Some(held) = self.pulls.of.get_mut(&task) {
			held.watch = None;
		}
	}

	fn change_pull(&mut self, task: TaskId, change: impl FnOnce(&mut Pull)) {
		let held = self.pulls.of.entry(task).or_default();
		let mut view = Pull::clone(&held.view);
		change(&mut view);
		if *held.view != view {
			held.view = Arc::new(view);
			let view = held.view.clone();
			self.tell(Update::Pull(task, view));
		}
		if let Some(held) = self.pulls.of.get_mut(&task)
			&& held.view.step.is_none()
			&& let Some(text) = held.to_mend.take()
		{
			self.mend_pull(task, text);
		}
	}

	fn keep_record(&mut self, task: TaskId, record: Record) {
		let held = self.pulls.of.entry(task).or_default();
		if held.record.as_ref() == Some(&record) {
			return;
		}
		held.record = Some(record.clone());
		let (Some(store), id) = (&self.store, task.0) else {
			return;
		};
		let written = store
			.db()
			.query_row("SELECT 1 FROM tasks WHERE id = ?1", [id], |_| Ok(()))
			.optional()
			.and_then(|there| match there {
				Some(()) => store
					.db()
					.execute(
						"INSERT OR REPLACE INTO pulls (task, record) VALUES (?1, ?2)",
						params![id, serde_json::to_string(&record).expect("plain data")],
					)
					.map(drop),
				None => Ok(()),
			});
		if let Err(error) = written {
			self.tell(Update::Failed(crate::StoreError::from(error).into()));
		}
	}

	/// What its pull request says of a task whose agent rests. None when it has none.
	pub(crate) fn pull_says(&self, task: TaskId) -> Option<TaskState> {
		let held = self.pulls.of.get(&task)?;
		let record = held.record.as_ref()?;
		let review = TaskState::Waiting(Need::Review { question: false });
		Some(if held.view.unsent {
			review
		} else if record.merged.is_some() {
			TaskState::Done
		} else if record.closed || record.waits {
			review
		} else {
			TaskState::Sent
		})
	}

	/// Puts a task that only waits for its pull request in the state that says.
	fn follow_pull_state(&mut self, task: TaskId) {
		let Some(state) = self.pull_says(task) else {
			return;
		};
		let waits = self.data.world.task(task).is_some_and(|task| {
			matches!(
				task.state,
				TaskState::Sent
					| TaskState::Done
					| TaskState::Waiting(Need::Review { question: false })
			)
		});
		if waits {
			self.set_state(task, state);
		}
	}

	/// Whether its pull request was merged, for the board.
	pub(crate) fn is_merged(&self, task: TaskId) -> bool {
		let record = self
			.pulls
			.of
			.get(&task)
			.and_then(|held| held.record.as_ref());
		record.is_some_and(|record| record.merged.is_some())
	}

	/// Whether its pull request waits for an answer, or got a yes.
	pub(crate) fn is_out(&self, task: TaskId) -> bool {
		let record = self
			.pulls
			.of
			.get(&task)
			.and_then(|held| held.record.as_ref());
		record.is_some_and(|record| record.merged.is_some() || record.is_open())
	}

	pub(crate) fn has_pull(&self, task: TaskId) -> bool {
		self.pulls
			.of
			.get(&task)
			.is_some_and(|held| held.record.is_some())
	}
}
