use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::Agent;

/// How far the person lets what is spent go.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Caps {
	/// Only of the accounts where the person changed them.
	pub(crate) weeks: Vec<(Agent, WeekCaps)>,
	/// What an account stopped goes on by itself when it renews.
	pub goes_on: bool,
	/// What a task spends before it stops for the person to say.
	pub task_tokens: Option<u64>,
	/// How many times the same fails before its task stops.
	pub same_failure: Option<u8>,
	pub bots_at_once: u8,
}

impl Default for Caps {
	fn default() -> Self {
		Self {
			weeks: Vec::new(),
			goes_on: true,
			task_tokens: Some(5_000_000),
			same_failure: Some(3),
			bots_at_once: 3,
		}
	}
}

impl Caps {
	pub fn week(&self, agent: Agent) -> WeekCaps {
		let changed = self.weeks.iter().find(|(known, _)| *known == agent);
		changed.map(|(_, week)| *week).unwrap_or_default()
	}

	pub fn set_week(&mut self, agent: Agent, week: WeekCaps) {
		self.weeks.retain(|(known, _)| *known != agent);
		self.weeks.push((agent, week));
	}
}

/// Where in the week of an account something happens, in hundredths of what its plan gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekCaps {
	/// The person is told.
	pub warn: u8,
	/// Its tasks stop.
	pub stop: u8,
}

impl Default for WeekCaps {
	fn default() -> Self {
		Self { warn: 80, stop: 95 }
	}
}

/// What a task got to, and why it does not go on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cap {
	/// Its account has spent what it may until it renews. With `used_up` it was the agent who said
	/// there is no more, and not the person.
	Account {
		renews_at: Option<SystemTime>,
		used_up: bool,
	},
	/// It spent this much since the person last said to go on.
	Tokens { most: u64 },
	/// The same failed this many times.
	Failures { what: String, times: u32 },
}
