use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::{Act, Area, Attempt, Guardrail, Limit, Measure, Place, Verdict, Watch, judge};
use crate::{Agent, BotShape, Included, plan::PlanRule};

/// What holds in a project: its guardrails, who reviews the work and when a plan is asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Harness {
	pub guardrails: Vec<Guardrail>,
	pub reviewers: Vec<Reviewer>,
	/// How many times the work can go back to be written after a review finds something.
	pub rounds: u8,
	pub plan: PlanRule,
	pub amounts: Amounts,
}

/// The steps that every task goes through, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
	Plan,
	Write,
	Check,
	Review,
	Audit,
}

impl Stage {
	pub const ALL: [Self; 5] = [
		Self::Plan,
		Self::Write,
		Self::Check,
		Self::Review,
		Self::Audit,
	];
	/// Where a review that finds something goes back to.
	pub const BACK_TO: Self = Self::Write;
}

/// An agent that looks at the work of others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reviewer {
	pub name: String,
	/// It is one of the app, whose name is in the words of the window.
	#[serde(default)]
	pub included: Option<Included>,
	pub shape: BotShape,
	/// As 0xRRGGBB.
	pub color: u32,
	pub last_ran: Option<SystemTime>,
}

/// How much can be spent, and how much can work at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amounts {
	pub weeks: Vec<Week>,
	/// What stopped because of the week goes on by itself when the week starts again.
	pub resume: bool,
	/// Tokens of each task.
	pub task_tokens: Option<u64>,
	/// Times in a row with the same failure.
	pub same_failure: Option<u8>,
	pub tasks: u8,
	pub bots: u8,
}

/// Shares of the week of an agent's plan, out of 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Week {
	pub agent: Agent,
	pub warn: Option<u8>,
	pub stop: Option<u8>,
}

impl Default for Amounts {
	fn default() -> Self {
		let week = |agent| Week {
			agent,
			warn: Some(80),
			stop: Some(95),
		};
		Self {
			weeks: vec![week(Agent::Claude), week(Agent::Codex)],
			resume: true,
			task_tokens: Some(5_000_000),
			same_failure: Some(3),
			tasks: 4,
			bots: 3,
		}
	}
}

impl Amounts {
	pub fn limits(&self) -> Vec<Limit> {
		let limit = |of, at: Option<u64>, act| {
			at.map(|at| Limit {
				watch: Watch::Amount { of, at },
				act,
			})
		};
		let weeks = self.weeks.iter().flat_map(|week| {
			let of = Measure::Week(week.agent);
			[
				limit(of, week.warn.map(u64::from), Act::Warn),
				limit(of, week.stop.map(u64::from), Act::Stop),
			]
		});
		weeks
			.chain([
				limit(Measure::TaskTokens, self.task_tokens, Act::Stop),
				limit(
					Measure::SameFailure,
					self.same_failure.map(u64::from),
					Act::Stop,
				),
				limit(Measure::Tasks, Some(self.tasks.into()), Act::Stop),
				limit(Measure::Bots, Some(self.bots.into()), Act::Stop),
			])
			.flatten()
			.collect()
	}
}

impl Default for Harness {
	/// What a project has before anybody talks about it.
	fn default() -> Self {
		Self {
			guardrails: Guardrail::starting(),
			reviewers: Vec::new(),
			rounds: 3,
			plan: PlanRule::default(),
			amounts: Amounts::default(),
		}
	}
}

impl Harness {
	/// What its limits and its amounts say of an attempt. The guardrails of other projects are left
	/// out, so it can hold the ones of all of them.
	pub fn judge(&self, place: &Place, attempt: &Attempt) -> Verdict {
		let amounts = self.amounts.limits();
		let guardrails = self
			.guardrails
			.iter()
			.filter(|guardrail| guardrail.scope.holds_in(place.project))
			.flat_map(|guardrail| {
				guardrail
					.limits()
					.iter()
					.map(|limit| (Some(&guardrail.id), limit))
			});
		judge(
			guardrails.chain(amounts.iter().map(|limit| (None, limit))),
			place,
			attempt,
		)
	}

	pub fn in_area(&self, area: Area) -> impl Iterator<Item = &Guardrail> {
		self.guardrails
			.iter()
			.filter(move |guardrail| guardrail.area == area)
	}

	/// The ones to show when there is no room for all: first the ones that the person has not seen.
	pub fn first(&self, count: usize) -> Vec<&Guardrail> {
		let (new, old): (Vec<_>, Vec<_>) =
			self.guardrails.iter().partition(|guardrail| guardrail.new);
		new.into_iter().chain(old).take(count).collect()
	}
}
