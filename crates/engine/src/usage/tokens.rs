use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{
	Agent, BotId, ProjectId, TaskId, Update,
	engine::State,
	project::{AgentTokens, Day, Period, day_of},
};

/// What has been spent in tokens, whoever spent it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Usage {
	pub period: Period,
	pub from: Day,
	pub to: Day,
	/// Every day from `from` to `to`, also those with nothing.
	pub days: Vec<DayTokens>,
	pub tokens: Vec<AgentTokens>,
	/// The one that spent most first.
	pub spenders: Vec<SpenderTokens>,
	/// Something was spent, in this period or before.
	pub started: bool,
	/// The last tasks that spent something, with all that each one spent, the last one first.
	pub recent: Vec<RecentTask>,
}

impl Usage {
	pub fn total(&self) -> u64 {
		self.tokens.iter().map(|agent| agent.tokens).sum()
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayTokens {
	pub day: Day,
	pub tokens: Vec<AgentTokens>,
}

/// Who spends. A bot that works in a project is who spends, and not the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Spender {
	Project(ProjectId),
	Bot(BotId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpenderTokens {
	pub spender: Spender,
	pub tokens: Vec<AgentTokens>,
}

impl SpenderTokens {
	pub fn total(&self) -> u64 {
		self.tokens.iter().map(|agent| agent.tokens).sum()
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentTask {
	pub task: TaskId,
	pub title: String,
	pub tokens: u64,
}

/// What somebody spent in one day with one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spending {
	pub day: Day,
	pub spender: Spender,
	pub agent: Agent,
	pub tokens: u64,
}

/// By the order in which agents are shown.
type ByAgent = BTreeMap<u8, AgentTokens>;

fn add(to: &mut ByAgent, spent: &Spending) {
	let none = AgentTokens {
		agent: spent.agent,
		tokens: 0,
	};
	to.entry(spent.agent as u8).or_insert(none).tokens += spent.tokens;
}

/// Adds up what was spent in `period`, which ends `today`.
pub fn add_up(spent: &[Spending], recent: Vec<RecentTask>, period: Period, today: Day) -> Usage {
	let first = || spent.iter().map(|spent| spent.day).min();
	let from = (period.since(today))
		.or_else(first)
		.unwrap_or(today)
		.min(today);
	let mut days: BTreeMap<Day, ByAgent> = from
		.iter_days()
		.take_while(|day| *day <= today)
		.map(|day| (day, ByAgent::new()))
		.collect();
	let (mut tokens, mut spenders) = (ByAgent::new(), BTreeMap::<Spender, ByAgent>::new());
	for spent in spent.iter().filter(|spent| spent.tokens > 0) {
		// What was noted with the clock in another year is in none of the days.
		let Some(day) = days.get_mut(&spent.day) else {
			continue;
		};
		add(day, spent);
		add(&mut tokens, spent);
		add(spenders.entry(spent.spender).or_default(), spent);
	}
	let list = |tokens: ByAgent| tokens.into_values().collect();
	let mut spenders: Vec<_> = spenders
		.into_iter()
		.map(|(spender, tokens)| SpenderTokens {
			spender,
			tokens: list(tokens),
		})
		.collect();
	spenders.sort_by_key(|spender| std::cmp::Reverse(spender.total()));
	Usage {
		period,
		from,
		to: today,
		days: days
			.into_iter()
			.map(|(day, tokens)| DayTokens {
				day,
				tokens: list(tokens),
			})
			.collect(),
		tokens: list(tokens),
		spenders,
		started: spent.iter().any(|spent| spent.tokens > 0),
		recent,
	}
}

impl State {
	/// Tells what was spent in a period, and again each time something else is.
	pub(crate) fn open_usage(&mut self, period: Period) {
		self.accounts.open.insert(self.clients.asker(), period);
		self.tell_usage();
	}

	/// Notes what somebody has just spent. Whoever spends tokens says it here, once.
	pub(crate) fn spend(&self, spender: Spender, agent: Agent, tokens: u64) {
		let Some(store) = self.store.as_ref().filter(|_| tokens > 0) else {
			return;
		};
		let spent = Spending {
			day: today(),
			spender,
			agent,
			tokens,
		};
		match store.add_spending(spent) {
			Ok(()) => self.tell_usage(),
			Err(error) => self.tell(Update::Failed(error.into())),
		}
	}

	fn tell_usage(&self) {
		let open: HashSet<Period> = self.accounts.open.values().copied().collect();
		if open.is_empty() {
			return;
		}
		let Some(store) = &self.store else {
			for usage in open.iter().filter_map(|period| self.data.usage.get(period)) {
				self.tell(Update::Usage(usage.clone()));
			}
			return;
		};
		let read = store
			.spending()
			.and_then(|spent| Ok((spent, store.recent_tasks()?)));
		match read {
			Ok((spent, recent)) => {
				for period in open {
					let usage = add_up(&spent, recent.clone(), period, today());
					self.tell(Update::Usage(usage.into()));
				}
			}
			Err(error) => self.tell(Update::Failed(error.into())),
		}
	}
}

fn today() -> Day {
	day_of(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn spent(day: u32, spender: Spender, agent: Agent, tokens: u64) -> Spending {
		Spending {
			day: Day::from_ymd_opt(2026, 12, day).unwrap(),
			spender,
			agent,
			tokens,
		}
	}

	#[test]
	fn adds_up_by_day_by_agent_and_by_who_spent() {
		let (shop, bot) = (Spender::Project(ProjectId(2)), Spender::Bot(BotId(1)));
		let all = [
			spent(1, shop, Agent::Claude, 900),
			spent(25, shop, Agent::Codex, 10),
			spent(25, bot, Agent::Claude, 40),
			spent(31, shop, Agent::Claude, 20),
			spent(31, shop, Agent::Codex, 5),
		];
		let today = Day::from_ymd_opt(2026, 12, 31).unwrap();
		let week = add_up(&all, Vec::new(), Period::Week, today);
		assert_eq!((week.days.len(), week.total()), (7, 75));
		let of = |tokens: &[AgentTokens]| -> Vec<(Agent, u64)> {
			tokens.iter().map(|it| (it.agent, it.tokens)).collect()
		};
		assert_eq!(of(&week.tokens), [(Agent::Claude, 60), (Agent::Codex, 15)]);
		assert_eq!(
			of(&week.days[0].tokens),
			[(Agent::Claude, 40), (Agent::Codex, 10)]
		);
		assert!(week.days[1].tokens.is_empty());
		let who: Vec<_> = (week.spenders.iter())
			.map(|it| (it.spender, it.total()))
			.collect();
		assert_eq!(who, [(bot, 40), (shop, 35)]);

		let all = add_up(&all, Vec::new(), Period::All, today);
		assert_eq!((all.days.len(), all.total()), (31, 975));
		let none = add_up(&[], Vec::new(), Period::All, today);
		assert!(!none.started && none.days.len() == 1);
	}
}
