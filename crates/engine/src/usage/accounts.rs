use std::{
	collections::HashMap,
	sync::Arc,
	thread,
	time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use super::{Cap, Caps, WeekCaps};
use crate::{
	Agent, Update,
	agent::{HOURS, Quota, WEEK, Window},
	clients::Viewer,
	engine::State,
	project::Period,
};

/// What is known of the account of an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountUse {
	pub agent: Agent,
	/// Without the windows that have renewed since the agent spoke of them.
	pub quota: Quota,
	/// It got to where its tasks stop.
	pub stopped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
	Warning,
	Stop,
}

impl Mark {
	/// The one a week has got to, and the hundredths it is at.
	fn of(week: &Window, caps: WeekCaps) -> Option<(Self, u8)> {
		match week.used {
			used if used >= caps.stop.into() => Some((Self::Stop, caps.stop)),
			used if used >= caps.warn.into() => Some((Self::Warning, caps.warn)),
			_ => None,
		}
	}
}

/// When a week will have got to `stop` hundredths if it goes on as until now. None when it lasts
/// until it renews, or it is too soon to say.
pub fn runs_out(week: &Window, stop: u8, now: SystemTime) -> Option<SystemTime> {
	let (renews_at, stop) = (week.renews_at?, f32::from(stop));
	let began = renews_at.checked_sub(WEEK)?;
	let gone = now.duration_since(began).ok()?;
	if gone < WEEK / 10 || week.used < 10. || week.used >= stop {
		return None;
	}
	let at = began + gone.mul_f32(stop / week.used);
	(at < renews_at).then_some(at)
}

/// How often it is looked at whether an account has renewed.
const LOOK: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(crate) struct Accounts {
	known: HashMap<Agent, Known>,
	told: Arc<[AccountUse]>,
	/// What the page of the usage shows in each window, once it has been opened.
	pub(super) open: HashMap<Viewer, Period>,
}

impl Accounts {
	pub(crate) fn leave(&mut self, viewer: Viewer) {
		self.open.remove(&viewer);
	}
}

/// What is kept of an account until the next time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
	quota: Quota,
	/// The last mark that was told, in hundredths, and the week it was of.
	told: Option<(u8, Option<SystemTime>)>,
}

fn is_over(window: &Window, lasts: Duration, now: SystemTime) -> bool {
	now >= window.renews_at.unwrap_or(window.seen_at + lasts)
}

/// The agents say the same date with some seconds more or less.
fn same_week(one: Option<SystemTime>, other: Option<SystemTime>) -> bool {
	let (Some(one), Some(other)) = (one, other) else {
		return one == other;
	};
	let apart = one
		.duration_since(other)
		.or_else(|_| other.duration_since(one));
	apart.is_ok_and(|apart| apart < WEEK / 14)
}

impl Accounts {
	/// Why no task of this agent can work now.
	pub(crate) fn stop(&self, agent: Agent, caps: &Caps, now: SystemTime) -> Option<Cap> {
		let week = self.known.get(&agent)?.quota.week?;
		let is_stopped = !is_over(&week, WEEK, now) && week.used >= caps.week(agent).stop.into();
		is_stopped.then_some(Cap::Account {
			renews_at: week.renews_at,
			used_up: false,
		})
	}

	/// What its agent last said of its week.
	pub(crate) fn week(&self, agent: Agent) -> Option<Window> {
		self.known.get(&agent)?.quota.week
	}

	/// The mark the week of this agent has got to, with the week itself. Its date is the one it had
	/// when it was first told, since the agents move it some seconds.
	pub(crate) fn mark(&self, agent: Agent, caps: &Caps) -> Option<(Mark, Window)> {
		let known = self.known.get(&agent)?;
		let week = known.quota.week?;
		let (_, renews_at) = known.told?;
		let (mark, _) = Mark::of(&week, caps.week(agent))?;
		same_week(renews_at, week.renews_at).then_some((mark, Window { renews_at, ..week }))
	}
}

impl State {
	/// Brings what was known of the accounts, and goes on with what one of them stopped and has
	/// renewed since. From here on it is looked at by itself.
	pub(crate) fn load_accounts(&mut self) {
		let Some(store) = &self.store else {
			self.accounts.told = self.data.accounts.clone();
			if !self.accounts.told.is_empty() {
				self.tell(Update::Accounts(self.accounts.told.clone()));
			}
			return;
		};
		match store.accounts() {
			Ok(known) => self.accounts.known = known.into_iter().collect(),
			Err(error) => self.tell(Update::Failed(error.into())),
		}
		self.open_stopped_places();
		self.settle_accounts(SystemTime::now());
		let back = self.back();
		// The clock can change and the computer sleeps, so each time it is the date what is looked at,
		// and never how long it has been.
		let look = move || loop {
			thread::sleep(LOOK);
			if !back.apply(|state| state.settle_accounts(SystemTime::now())) {
				break;
			}
		};
		let started = thread::Builder::new().name("accounts".into()).spawn(look);
		started.expect("the system can start a thread");
	}

	/// What an agent has just said of its account.
	pub(crate) fn hear_quota(&mut self, agent: Agent, quota: Quota) {
		let known = self.accounts.known.entry(agent).or_default();
		let before = *known;
		known.quota.hear(quota);
		if *known != before {
			self.save_account(agent);
			self.settle_accounts(SystemTime::now());
		}
	}

	/// Somebody has signed in, and it can be another person.
	pub(crate) fn forget_account(&mut self, agent: Agent) {
		if self.accounts.known.remove(&agent).is_some() {
			self.save_account(agent);
			self.settle_accounts(SystemTime::now());
		}
	}

	/// Puts the tasks as their accounts are at `now`. It is for when anything of it changes, and does
	/// nothing when nothing has.
	pub(crate) fn settle_accounts(&mut self, now: SystemTime) {
		if self.store.is_none() {
			return;
		}
		let mut renewed = Vec::new();
		for (agent, known) in &mut self.accounts.known {
			let before = *known;
			known
				.quota
				.hours
				.take_if(|hours| is_over(hours, HOURS, now));
			known.quota.week.take_if(|week| is_over(week, WEEK, now));
			if *known != before {
				renewed.push(*agent);
			}
		}
		for agent in renewed {
			self.save_account(agent);
		}
		self.note_accounts(now);
		self.keep_marks();
		self.keep_to_accounts(now);
		self.keep_bots_to_accounts(now);
	}

	fn note_accounts(&mut self, now: SystemTime) {
		let mut accounts: Vec<_> = (self.accounts.known.iter())
			.filter(|(_, known)| known.quota != Quota::default())
			.map(|(&agent, known)| AccountUse {
				agent,
				quota: known.quota,
				stopped: (self.accounts.stop(agent, &self.settings.caps, now)).is_some(),
			})
			.collect();
		accounts.sort_by_key(|account| account.agent as u8);
		if *self.accounts.told != *accounts {
			self.accounts.told = accounts.into();
			self.tell_accounts();
		}
	}

	pub(crate) fn tell_accounts(&self) {
		self.tell(Update::Accounts(self.accounts.told.clone()));
	}

	/// Each mark is told once in a week, also if Astreo is closed in between.
	fn keep_marks(&mut self) {
		let mut reached = Vec::new();
		for (&agent, known) in &mut self.accounts.known {
			let Some(week) = known.quota.week else {
				continue;
			};
			let Some((_, at)) = Mark::of(&week, self.settings.caps.week(agent)) else {
				continue;
			};
			let is_old = |(told, renews_at)| at <= told && same_week(renews_at, week.renews_at);
			if !known.told.is_some_and(is_old) {
				known.told = Some((at, week.renews_at));
				reached.push(agent);
			}
		}
		for agent in reached {
			self.save_account(agent);
		}
	}

	fn save_account(&self, agent: Agent) {
		let known = self.accounts.known.get(&agent).copied();
		if let Some(store) = &self.store
			&& let Err(error) = store.save_account(agent, &known.unwrap_or_default())
		{
			self.tell(Update::Failed(error.into()));
		}
	}
}

#[cfg(test)]
mod tests {
	use std::time::UNIX_EPOCH;

	use super::*;

	const HOUR: Duration = Duration::from_secs(3600);

	#[test]
	fn a_week_that_is_spent_too_fast_says_until_when() {
		let renews_at = UNIX_EPOCH + 10 * WEEK;
		let window = |used| Window {
			used,
			renews_at: Some(renews_at),
			seen_at: renews_at,
		};
		// Half of the week is gone.
		let now = renews_at - WEEK / 2;
		assert_eq!(runs_out(&window(40.), 95, now), None);
		let at = runs_out(&window(60.), 90, now).unwrap();
		let left = at.duration_since(now).unwrap();
		assert_eq!(left.as_secs() / 3600, 42);
		// It is over, or it has just begun.
		assert_eq!(runs_out(&window(96.), 95, now), None);
		let early = renews_at - WEEK + HOUR;
		assert_eq!(runs_out(&window(12.), 95, early), None);
	}

	#[test]
	fn a_date_that_moves_some_seconds_is_of_the_same_week() {
		let date = UNIX_EPOCH + 10 * WEEK;
		assert!(same_week(Some(date), Some(date + Duration::from_secs(2))));
		assert!(same_week(Some(date + HOUR), Some(date)));
		assert!(!same_week(Some(date), Some(date + WEEK)));
		assert!(!same_week(None, Some(date)));
	}
}
