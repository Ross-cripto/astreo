//! What a task does when it, or its account, gets to one of the caps of the person: its turn is cut,
//! it says why, and it goes on from there when it can.

use std::{
	mem,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{Halt, Now, Stage};
use crate::{
	Cap, Task, TaskId, TaskState, Update,
	agent::{Failing, Quota, Trouble},
	engine::State,
};

impl State {
	/// Why the account of a task does not let it work now.
	pub(super) fn account_cap(&self, task: TaskId) -> Option<Cap> {
		let agent = self.data.world.task(task)?.agent;
		self.accounts
			.stop(agent, &self.settings.caps, SystemTime::now())
	}

	/// Brings the places of the tasks that stopped another day, which go on by themselves.
	pub(crate) fn open_stopped_places(&mut self) {
		let paused = |task: &&Arc<Task>| task.state == TaskState::Paused;
		let paused: Vec<_> = (self.data.world.tasks().filter(paused))
			.map(|task| task.id)
			.collect();
		for task in paused {
			match self.stored_place(task) {
				Ok(kept) if kept.cap.is_some() => _ = self.place(task),
				Ok(_) => {}
				Err(error) => self.tell(Update::Failed(error.into())),
			}
		}
	}

	/// Stops the tasks of the accounts that got to their stop, and goes on with those of the ones that
	/// have renewed, or have more room now.
	pub(crate) fn keep_to_accounts(&mut self, now: SystemTime) {
		let tasks: Vec<_> = (self.data.world.tasks())
			.filter(|task| self.places.of.contains_key(&task.id))
			.map(|task| (task.id, task.agent))
			.collect();
		for (task, agent) in tasks {
			let Some(place) = self.places.of.get(&task) else {
				continue;
			};
			let cap = match &place.stage {
				Stage::On(_) => &place.cap,
				_ => &place.kept.cap,
			};
			if matches!(cap, Some(Cap::Tokens { .. } | Cap::Failures { .. })) {
				continue;
			}
			if let Some(stop) = self.accounts.stop(agent, &self.settings.caps, now) {
				self.cap(task, stop);
				continue;
			}
			let is_free = match cap {
				Some(Cap::Account { renews_at, used_up }) => {
					!used_up || renews_at.is_some_and(|at| at <= now)
				}
				_ => false,
			};
			if is_free && (self.settings.caps.goes_on || place.desk.halt.is_none()) {
				self.retry_agent(task);
			}
		}
	}

	/// Stops a task that got to a cap.
	pub(super) fn cap(&mut self, task: TaskId, cap: Cap) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		match &place.stage {
			Stage::On(_) if place.cap.as_ref() == Some(&cap) => {}
			Stage::On(session) => {
				session.hold();
				place.cap = Some(cap);
				self.show_cap(task);
			}
			Stage::Starting | Stage::Waiting => self.keep_from_starting(task, cap),
			Stage::Off if place.kept.cap.as_ref().is_some_and(|known| *known != cap) => {
				self.keep_from_starting(task, cap);
			}
			Stage::Off => {}
		}
	}

	pub(super) fn keep_from_starting(&mut self, task: TaskId, cap: Cap) {
		if let Some(place) = self.places.of.get_mut(&task) {
			place.kept.cap = Some(cap.clone());
		}
		self.halt(task, Halt::Cap(cap));
	}

	/// An agent that is stopped only says why when it has something to go on with.
	pub(super) fn show_cap(&mut self, task: TaskId) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if !matches!(place.stage, Stage::On(_)) {
			return;
		}
		let waits = place.kept.unfinished
			|| place.desk.unsent > 0
			|| place.finish.has_told()
			|| matches!(place.desk.now, Now::Working { .. });
		let cap = place.cap.clone().filter(|_| waits);
		place.kept.cap.clone_from(&cap);
		self.show_desk(task, |desk| desk.halt = cap.map(Halt::Cap));
	}

	/// The person wants a task to go on, or its account does. Only the account can still say no.
	pub(super) fn lift_cap(&mut self, task: TaskId) {
		let stop = self.account_cap(task);
		let most = self.settings.caps.task_tokens;
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if most.is_some_and(|most| place.spent_since() >= most) {
			place.kept.tokens_from = place.spent;
		}
		let Stage::On(session) = &place.stage else {
			place.kept.cap = None;
			return;
		};
		if mem::replace(&mut place.cap, stop.clone()).is_some() && stop.is_none() {
			session.go_on();
		}
		self.show_cap(task);
	}

	/// What the agent said of its account, and whether the task got to something.
	pub(super) fn keep_to_caps(
		&mut self,
		task: TaskId,
		quota: Option<Quota>,
		failing: Option<Failing>,
	) {
		let Some(agent) = self.data.world.task(task).map(|task| task.agent) else {
			return;
		};
		if let Some(place) = self.places.of.get_mut(&task)
			&& place.quota != quota
		{
			let before = mem::replace(&mut place.quota, quota).unwrap_or_default();
			if let Some(mut said) = quota {
				// Another task of the account can know better what this one said before.
				said.hours.take_if(|hours| before.hours == Some(*hours));
				said.week.take_if(|week| before.week == Some(*week));
				self.hear_quota(agent, said);
			}
		}
		let caps = &self.settings.caps;
		let Some(place) = self
			.places
			.of
			.get(&task)
			.filter(|place| place.cap.is_none())
		else {
			return;
		};
		let cap = match &place.desk.now {
			Now::Working { .. } => {
				let most = caps.task_tokens.filter(|most| place.spent_since() >= *most);
				let failed = || {
					let most = caps.same_failure?;
					let Failing { what, times } = failing.filter(|it| it.times >= most.into())?;
					Some(Cap::Failures { what, times })
				};
				most.map(|most| Cap::Tokens { most }).or_else(failed)
			}
			Now::Idle { trouble } | Now::Gone { trouble } => match trouble {
				Some(Trouble::NoQuota { resets_at }) => {
					let renews_at = resets_at.and_then(|at| u64::try_from(at).ok());
					let renews_at = renews_at.map(|at| UNIX_EPOCH + Duration::from_secs(at));
					// One that is over is of before it went on.
					let is_over = renews_at.is_some_and(|at| at <= SystemTime::now());
					(!is_over).then_some(Cap::Account {
						renews_at,
						used_up: true,
					})
				}
				_ => None,
			},
			_ => None,
		};
		if let Some(cap) = cap {
			self.cap(task, cap);
		}
	}
}
