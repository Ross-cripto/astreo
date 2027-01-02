//! An agent of the market in a task of the person, to see what it finds before it is taken. It looks at
//! what the agent that it does the job of saw there, in a [`visit`](super::visit) like all the others,
//! and nobody else hears of it: neither the task, nor the one that writes, nor what the agents found.
//! There is one at a time.

use std::{sync::Arc, time::SystemTime};

use super::visit::Why;
use crate::{
	NotLooked, TaskId, Trying, Untried, Update,
	agents::{of_market, proof::Glance},
	engine::State,
};

/// What it was asked.
pub(super) struct Trial {
	listing: String,
	/// What the other one saw. Two that did not see the same can't be compared.
	pub files: Vec<(String, u64)>,
}

impl State {
	/// The person said yes to what it spends, if it has not looked there before.
	pub(crate) fn try_agent(&mut self, listing: &str, task: TaskId) {
		let agents = &self.data.agents;
		let known = agents.to_try.iter();
		let mut known = known.filter(|it| it.listing == listing && it.task == task);
		let Some(known) = known.next().cloned() else {
			return;
		};
		self.leave_trial();
		if known.is_tried {
			return self.show_trial(listing, task);
		}
		let Some(listed) = self.data.agents.market.iter().find(|it| it.key == listing) else {
			return;
		};
		let (who, seen) = (of_market(listed), self.seen_by_rival(listed, task));
		self.data.agents.trying = Some(Trying {
			listing: known.listing.clone(),
			task,
			title: known.title,
			failed: None,
		});
		let Some(seen) = seen.filter(|_| self.resting_copy(task).is_some()) else {
			return self.trial_failed(Untried::Changed);
		};
		let trial = Trial {
			listing: known.listing,
			files: seen.files,
		};
		self.visit(task, Arc::new(who), Why::Trial(trial));
		if self.places.trial.is_none() && self.is_trying() {
			self.trial_failed(Untried::NotLooked(NotLooked::Failed));
		}
	}

	fn is_trying(&self) -> bool {
		let trying = &self.data.agents.trying;
		trying.as_ref().is_some_and(|it| it.failed.is_none())
	}

	/// Ends the one that goes on. Nothing of it is kept.
	pub(crate) fn leave_trial(&mut self) {
		self.data.agents.trying = None;
		if let Some((_, visit)) = self.places.trial.take() {
			self.places.end(visit.leave());
		}
	}

	pub(super) fn leave_trial_of(&mut self, task: TaskId) {
		if self
			.places
			.trial
			.as_ref()
			.is_some_and(|(of, _)| *of == task)
		{
			self.leave_trial();
			self.tell_visits();
		}
	}

	pub(super) fn trial_ends(&mut self, seen: Result<Glance, Untried>) {
		let Some((task, visit)) = self.places.trial.take() else {
			return;
		};
		let listing = match &visit.why {
			Why::Trial(trial) => trial.listing.clone(),
			_ => return,
		};
		self.places.end(visit.leave());
		match seen {
			Ok(glance) => {
				self.data.agents.trying = None;
				if let Some(store) = &self.store
					&& let Err(error) = store.keep_trial(&listing, task, &glance, SystemTime::now())
				{
					self.tell(Update::Failed(error.into()));
				}
				self.show_trial(&listing, task);
			}
			Err(why) => self.trial_failed(why),
		}
		self.tell_visits();
	}

	fn trial_failed(&mut self, why: Untried) {
		if let Some(trying) = &mut self.data.agents.trying {
			trying.failed = Some(why);
		}
	}
}
