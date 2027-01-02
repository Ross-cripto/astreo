//! The figures of the summary of a project and the rows of its tasks.

use std::{
	collections::{BTreeMap, HashSet},
	time::{Duration, SystemTime},
};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::{Day, Error, FileStat};
use crate::{
	Agent, TaskId,
	forge::{self, PullRequest},
};

/// The day it was, where this computer is.
pub fn day_of(time: SystemTime) -> Day {
	DateTime::<Local>::from(time).date_naive()
}

/// What a task spent and did, as the engine records it.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskUse {
	pub task: TaskId,
	pub title: String,
	pub agent: Agent,
	pub discarded: bool,
	pub finished: Option<Finished>,
	pub days: Vec<Use>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
	pub day: Day,
	pub asked_changes: bool,
}

/// What a task spent in one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
	pub day: Day,
	pub tokens: u64,
	pub worked: Duration,
}

/// The lines one commit changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitLines {
	pub day: Day,
	pub files: Vec<FileStat>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Period {
	Week,
	#[default]
	Month,
	All,
}

impl Period {
	fn days(self) -> Option<u64> {
		match self {
			Self::Week => Some(7),
			Self::Month => Some(30),
			Self::All => None,
		}
	}

	/// The first day it takes, counting back from `today`, or none for all of it.
	pub fn since(self, today: Day) -> Option<Day> {
		let days = self.days()?;
		today.checked_sub_days(chrono::Days::new(days - 1))
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
	pub period: Period,
	pub from: Day,
	pub to: Day,
	/// Every day from `from` to `to`, also those with nothing.
	pub days: Vec<DayTotals>,
	pub tokens: Vec<AgentTokens>,
	/// What the same number of days before spent, if they spent anything.
	pub previous_tokens: Option<u64>,
	pub finished: usize,
	pub finished_without_changes: usize,
	pub worked: Duration,
	pub worked_per_task: Duration,
	pub added: u64,
	pub removed: u64,
	pub files: usize,
	/// Every task that spent something, the one that spent most first.
	pub by_task: Vec<TaskTokens>,
	/// Some task has spent something, in this period or before.
	pub started: bool,
	/// Why the lines of code are not known. A folder without git is the usual one.
	pub no_lines: Option<Error>,
}

impl Summary {
	pub fn total_tokens(&self) -> u64 {
		self.tokens.iter().map(|agent| agent.tokens).sum()
	}

	/// Nothing has happened in the period, and there is no chart to draw.
	pub fn is_empty(&self) -> bool {
		self.total_tokens() == 0 && self.finished == 0 && self.added == 0 && self.removed == 0
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayTotals {
	pub day: Day,
	pub tokens: Vec<AgentTokens>,
	pub added: u64,
	pub removed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTokens {
	pub agent: Agent,
	pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskTokens {
	pub task: TaskId,
	pub title: String,
	pub agent: Agent,
	pub discarded: bool,
	pub tokens: u64,
}

/// Files no one writes by hand, whose lines would hide the rest.
pub(super) fn generated(path: &str) -> bool {
	let name = path.rsplit('/').next().unwrap_or(path);
	name.ends_with(".lock")
		|| name.ends_with(".min.js")
		|| name.ends_with(".min.css")
		|| matches!(
			name,
			"package-lock.json" | "pnpm-lock.yaml" | "npm-shrinkwrap.json" | "go.sum"
		)
}

/// Tokens by agent, in the order agents are shown.
type ByAgent = BTreeMap<u8, (Agent, u64)>;

/// Adds up what happened in `period`, which ends `today`.
pub fn summarize(
	tasks: &[TaskUse],
	commits: &[CommitLines],
	period: Period,
	today: Day,
) -> Summary {
	let from = period.since(today).unwrap_or_else(|| {
		let used = tasks
			.iter()
			.flat_map(|task| &task.days)
			.map(|used| used.day);
		let committed = commits.iter().map(|commit| commit.day);
		used.chain(committed).min().unwrap_or(today).min(today)
	});
	let within = |day: Day| (from..=today).contains(&day);
	let before = period.days().and_then(|days| {
		let first = from.checked_sub_days(chrono::Days::new(days))?;
		Some(first..from)
	});

	let mut days: BTreeMap<Day, (ByAgent, u64, u64)> = from
		.iter_days()
		.take_while(|day| *day <= today)
		.map(|day| (day, Default::default()))
		.collect();
	let mut agents = ByAgent::new();
	let mut previous = 0;
	let mut worked = Duration::ZERO;
	let mut by_task = Vec::new();
	let mut worked_on = 0;
	let mut finished = 0;
	let mut finished_without_changes = 0;
	for task in tasks {
		let order = task.agent as u8;
		let mut tokens = 0;
		let mut time = Duration::ZERO;
		for used in &task.days {
			if within(used.day) {
				tokens += used.tokens;
				time += used.worked;
				if let Some((day, ..)) = days.get_mut(&used.day)
					&& used.tokens > 0
				{
					day.entry(order).or_insert((task.agent, 0)).1 += used.tokens;
				}
			} else if before.as_ref().is_some_and(|days| days.contains(&used.day)) {
				previous += used.tokens;
			}
		}
		if tokens > 0 {
			agents.entry(order).or_insert((task.agent, 0)).1 += tokens;
			by_task.push(TaskTokens {
				task: task.task,
				title: task.title.clone(),
				agent: task.agent,
				discarded: task.discarded,
				tokens,
			});
		}
		worked += time;
		worked_on += u32::from(!time.is_zero());
		if let Some(end) = task.finished
			&& within(end.day)
			&& !task.discarded
		{
			finished += 1;
			finished_without_changes += usize::from(!end.asked_changes);
		}
	}
	by_task.sort_by(|one, other| {
		other
			.tokens
			.cmp(&one.tokens)
			.then(one.task.cmp(&other.task))
	});

	let mut added = 0;
	let mut removed = 0;
	let mut files = HashSet::new();
	for commit in commits.iter().filter(|commit| within(commit.day)) {
		for file in commit.files.iter().filter(|file| !generated(&file.path)) {
			let (more, less) = (file.added.unwrap_or(0), file.removed.unwrap_or(0));
			added += more;
			removed += less;
			files.insert(file.path.as_str());
			if let Some((_, day_added, day_removed)) = days.get_mut(&commit.day) {
				*day_added += more;
				*day_removed += less;
			}
		}
	}

	let list = |agents: ByAgent| {
		agents
			.into_values()
			.map(|(agent, tokens)| AgentTokens { agent, tokens })
			.collect()
	};
	Summary {
		period,
		from,
		to: today,
		days: days
			.into_iter()
			.map(|(day, (tokens, added, removed))| DayTotals {
				day,
				tokens: list(tokens),
				added,
				removed,
			})
			.collect(),
		tokens: list(agents),
		previous_tokens: (previous > 0).then_some(previous),
		finished,
		finished_without_changes,
		worked,
		worked_per_task: worked.checked_div(worked_on).unwrap_or_default(),
		added,
		removed,
		files: files.len(),
		by_task,
		started: tasks
			.iter()
			.any(|task| task.days.iter().any(|used| used.tokens > 0)),
		no_lines: None,
	}
}

/// What the list of tasks of a project shows besides the open tasks of [`World`](crate::World).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TasksPage {
	/// What each open task has changed so far.
	pub changed: Vec<(TaskId, Lines)>,
	/// The pull request of each task that has sent one. A merged one says when its task closes by
	/// itself: see [`forge::closes_at`].
	pub pull_requests: Vec<(TaskId, PullRequest)>,
	/// Why the pull requests could not be read now. Those of before stay.
	pub no_forge: Option<forge::Error>,
	/// Every closed one, the latest first.
	pub closed: Vec<ClosedTask>,
	pub missing_keys: Vec<MissingKey>,
	/// The branch a new task gets its copy of. None when the folder is not on one.
	pub copies: Option<String>,
	/// What a new task can start with, what was used last first.
	pub models: Vec<Model>,
	/// What could be done first, from what the person told when it was made. None once it has begun.
	pub first_steps: Vec<String>,
}

/// An agent, with the model it worked with the last time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
	pub agent: Agent,
	/// Empty when it has not worked yet.
	pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
	pub added: u64,
	pub removed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedTask {
	pub task: TaskId,
	pub title: String,
	pub agent: Agent,
	pub how: Closing,
	pub at: SystemTime,
	/// None when it closed before they were counted.
	pub lines: Option<Lines>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Closing {
	/// Days after its pull request was merged.
	ByItself,
	ByPerson,
	Discarded,
}

/// A key the project asks for and does not have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingKey {
	pub name: String,
	/// What does not work without it, in the words of whoever asked for it.
	pub why: String,
}

#[cfg(test)]
mod tests {
	use super::*;

	fn day(number: u32) -> Day {
		Day::from_ymd_opt(2026, 12, number).unwrap()
	}

	fn task(id: i64, agent: Agent, days: &[(u32, u64)]) -> TaskUse {
		TaskUse {
			task: TaskId(id),
			title: id.to_string(),
			agent,
			discarded: false,
			finished: Some(Finished {
				day: day(30),
				asked_changes: id == 1,
			}),
			days: days
				.iter()
				.map(|&(number, tokens)| Use {
					day: day(number),
					tokens,
					worked: Duration::from_secs(60),
				})
				.collect(),
		}
	}

	#[test]
	fn only_what_is_in_the_period_counts_and_the_one_before_compares() {
		let tasks = [
			task(1, Agent::Codex, &[(31, 5), (24, 7)]),
			task(2, Agent::Claude, &[(25, 10), (1, 1000)]),
		];
		let file = |path: &str| FileStat {
			path: path.into(),
			from: None,
			added: Some(3),
			removed: Some(1),
		};
		let commits = [
			CommitLines {
				day: day(31),
				files: vec![file("a"), file("Cargo.lock")],
			},
			CommitLines {
				day: day(26),
				files: vec![file("a")],
			},
			CommitLines {
				day: day(2),
				files: vec![file("b")],
			},
		];
		let summary = summarize(&tasks, &commits, Period::Week, day(31));
		assert_eq!((summary.from, summary.days.len()), (day(25), 7));
		assert_eq!(summary.total_tokens(), 15);
		assert_eq!(summary.tokens[0].agent, Agent::Claude);
		assert_eq!(summary.previous_tokens, Some(7));
		assert_eq!((summary.added, summary.removed, summary.files), (6, 2, 1));
		assert_eq!(summary.by_task[0].task, TaskId(2));
		assert_eq!((summary.finished, summary.finished_without_changes), (2, 1));
		assert_eq!(summary.worked_per_task, Duration::from_secs(60));

		let all = summarize(&tasks, &commits, Period::All, day(31));
		assert_eq!((all.from, all.total_tokens()), (day(1), 1022));
		assert_eq!(all.previous_tokens, None);
	}

	#[test]
	fn a_new_project_has_nothing_to_draw() {
		assert!(summarize(&[], &[], Period::All, day(31)).is_empty());
	}
}
