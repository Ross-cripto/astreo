//! The tasks of a bot, which it does by itself when their time comes.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::Schedule;
use crate::JobId;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
	pub id: JobId,
	pub name: String,
	/// What to do, as it is told to the bot.
	pub what: String,
	pub when: Schedule,
	pub view: View,
	pub tells: Tells,
	pub on: bool,
	/// When it is due. Kept with the rest, so what was missed while Astreo was closed is known.
	pub next: Option<SystemTime>,
	/// The last times it was done, the newest first.
	pub runs: Vec<Run>,
}

impl Job {
	pub const RUNS: usize = 60;

	/// What the person has to hear about a time it was done.
	pub fn is_news(&self, run: &Run) -> bool {
		match &self.tells {
			Tells::Always => true,
			Tells::Failing => !run.good,
			Tells::Over(limit) => {
				!run.good
					|| run
						.value
						.as_ref()
						.is_some_and(|value| value.amount > limit.amount)
			}
		}
	}
}

/// How it shows what came of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
	Chart,
	Card,
	#[default]
	Sentence,
}

/// When it calls the person. What came of it is in the conversation anyway.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tells {
	#[default]
	Always,
	Failing,
	/// Also when it fails.
	Over(Measure),
}

/// An amount and what it is of, such as 1.8 and `s`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measure {
	pub amount: f64,
	pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
	pub at: SystemTime,
	pub good: bool,
	pub value: Option<Measure>,
}
