//! Following an open pull request in a thread of its own, and closing the task of a merged one.

use std::{
	sync::{
		Arc,
		mpsc::{self, RecvTimeoutError},
	},
	thread,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{Opened, Waits};
use crate::{
	TaskId,
	engine::State,
	forge::{self, PullRequest},
	project::Closing,
};

/// A computer that sleeps does not count the time, so the clock is looked at every so often.
const NAP: Duration = Duration::from_secs(60 * 60);

impl State {
	/// Follows the pull request of a task, if it has one to follow.
	pub(crate) fn follow_pull(&mut self, task: TaskId) {
		let Some(held) = self.pulls.of.get(&task) else {
			return;
		};
		let Some(record) = held.record.clone() else {
			return;
		};
		if record.merged.is_some() {
			return self.close_when_due(task);
		}
		let (poke, poked) = mpsc::channel();
		let github = self.pulls.github.clone();
		let back = self.back();
		let (slug, number) = (record.slug(), record.number);
		thread::Builder::new()
			.name("pull request".into())
			.spawn(move || {
				forge::follow(
					|| github.pull_request(&slug, number),
					&poked,
					|told| back.apply(move |state| state.pull_read(task, number, told)),
				);
			})
			.expect("the system can start a thread");
		if let Some(held) = self.pulls.of.get_mut(&task) {
			held.watch = Some(poke);
		}
	}

	pub(crate) fn refresh_pull(&mut self, task: TaskId) {
		let Some(held) = self.pulls.of.get(&task) else {
			return;
		};
		let asked = held
			.watch
			.as_ref()
			.is_some_and(|poke| poke.send(()).is_ok());
		if !asked && self.data.world.task(task).is_some() {
			// It ended with something the person had to solve.
			self.change_pull(task, |pull| pull.unread = None);
			self.follow_pull(task);
		}
		self.look_for_unsent(task);
	}

	fn pull_read(
		&mut self,
		task: TaskId,
		number: u64,
		told: Result<Arc<PullRequest>, forge::Error>,
	) {
		let record = self
			.pulls
			.of
			.get(&task)
			.and_then(|held| held.record.clone());
		let Some(mut record) = record.filter(|record| record.number == number) else {
			return;
		};
		if self.data.world.task(task).is_none() {
			return self.leave_pull(task);
		}
		let mut read = match told {
			Ok(read) => read,
			Err(error) => return self.change_pull(task, |pull| pull.unread = Some(error)),
		};
		if let Some(answered) = record.answered {
			let since = UNIX_EPOCH + Duration::from_secs(answered);
			let is_new = |comment: &forge::Comment| comment.at.is_none_or(|at| at > since);
			Arc::make_mut(&mut read).to_answer.retain(is_new);
		}
		record.merged = match read.state {
			forge::State::Merged { at } => {
				Some(at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs())
			}
			_ => None,
		};
		record.closed = read.state == forge::State::Closed;
		let waits = Waits::of(&read);
		record.waits = if self.is_of_others(task) {
			// Merging it is not for the person to do.
			waits.for_agent()
		} else {
			waits.for_person()
		};
		let merged = record.merged.is_some();
		if let Some(commit) = read.merge_commit.as_ref().filter(|_| merged) {
			self.note_merged(task, commit);
		}
		self.keep_record(task, record);
		if !self.is_of_others(task) {
			self.note_checks(task, &read);
		}
		self.change_pull(task, |pull| {
			pull.unread = None;
			pull.opened = Some(Opened {
				number,
				url: read.url.clone(),
				state: read.state,
				read: Some(read),
			});
		});
		self.follow_pull_state(task);
		if merged {
			self.close_when_due(task);
		}
	}

	/// Counts again the days that each merged pull request has left, which the person changed.
	pub(crate) fn close_merged_when_due(&mut self) {
		let tasks: Vec<TaskId> = self.pulls.of.keys().copied().collect();
		for task in tasks {
			if self.data.world.task(task).is_some() {
				self.close_when_due(task);
			}
		}
	}

	/// Closes the task of a merged pull request some days after, unless it has work not sent.
	fn close_when_due(&mut self, task: TaskId) {
		let closes = self.closes_by_itself(task);
		self.change_pull(task, |pull| pull.closes = closes);
		let Some(held) = self.pulls.of.get_mut(&task) else {
			return;
		};
		let Some(record) = held.record.clone().filter(|record| !record.closed_task) else {
			return;
		};
		let Some(at) = record.merged_at() else {
			return;
		};
		let (hold, held_on) = mpsc::channel::<()>();
		held.watch = Some(hold);
		let back = self.back();
		let closes = forge::closes_at(at, self.settings.close_after_days);
		thread::Builder::new()
			.name("merged".into())
			.spawn(move || {
				loop {
					let left = closes.duration_since(SystemTime::now()).unwrap_or_default();
					if left.is_zero() {
						back.apply(move |state| state.close_merged(task));
						return;
					}
					match held_on.recv_timeout(left.min(NAP)) {
						Err(RecvTimeoutError::Timeout) => {}
						_ => return,
					}
				}
			})
			.expect("the system can start a thread");
	}

	/// When the task of a merged pull request is to close, if it is still going to.
	fn closes_by_itself(&self, task: TaskId) -> Option<SystemTime> {
		let record = self.pulls.of.get(&task)?.record.as_ref()?;
		let at = record.merged_at().filter(|_| !record.closed_task)?;
		// When that can't be read, the task stays.
		let back = (self.store.as_ref()).map(|store| store.was_brought_back(task));
		matches!(back, Some(Ok(false)))
			.then(|| forge::closes_at(at, self.settings.close_after_days))
	}

	fn close_merged(&mut self, task: TaskId) {
		let busy = self
			.data
			.world
			.task(task)
			.is_none_or(|known| known.state != crate::TaskState::Done);
		// The list of tasks closes them too. When it can't be read, the task stays.
		let stays = self
			.store
			.as_ref()
			.is_some_and(|store| !matches!(store.was_brought_back(task), Ok(false)));
		let record = self
			.pulls
			.of
			.get(&task)
			.and_then(|held| held.record.clone());
		let (false, Some(mut record)) = (busy || stays, record) else {
			return;
		};
		record.closed_task = true;
		self.keep_record(task, record);
		self.close(task, Closing::ByItself);
	}
}
