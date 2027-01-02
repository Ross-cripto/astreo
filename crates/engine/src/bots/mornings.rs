//! What the bot that comes with Astreo tells each morning and each evening: what waits for the
//! person. It is read from what the engine knows, so no model is called, and with nothing waiting
//! nothing is said.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{Brings, Hour, Measure, NewJob, Piece, Run, Said, Schedule, Tells, View, What};
use crate::{BotId, BotState, JobId, Need, TaskId, TaskState, engine::State, pulls::Waits};

/// One of those jobs as the app gives it, in the words of the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Morning {
	pub name: String,
	/// What it says it does. Once the person changes it, the job is like any other.
	pub what: String,
	pub at: Hour,
	/// What it says when one thing waits.
	pub one: String,
	/// And when more do, with `{n}` where their number goes.
	pub many: String,
}

/// Which job of a bot is one of those, and what it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tally {
	job: JobId,
	what: String,
	one: String,
	many: String,
}

impl State {
	/// Gives Ayudante those jobs, once in its life: the ones that the person removes stay removed.
	pub(super) fn give_mornings(&mut self, mornings: Vec<Morning>, now: SystemTime) {
		let mut bots = self.data.world.bots.iter().map(|bot| bot.id);
		let Some(bot) = bots.find(|bot| self.inside(*bot).helper) else {
			return;
		};
		if self.inside(bot).mornings.is_some() {
			return;
		}
		let mut tallies = Vec::new();
		for morning in mornings {
			let new = NewJob {
				name: morning.name,
				what: morning.what.clone(),
				when: Schedule::Daily { at: morning.at },
				view: View::Card,
				tells: Tells::Always,
				runs: Vec::new(),
			};
			if self.add_job(bot, new, now) {
				tallies.push(Tally {
					job: JobId(self.inside(bot).last),
					what: morning.what,
					one: morning.one,
					many: morning.many,
				});
			}
		}
		self.change_inside(bot, |inside| inside.mornings = Some(tallies));
	}

	pub(super) fn tally_of(&self, bot: BotId, job: JobId) -> Option<Tally> {
		let inside = self.inside(bot);
		let what = &inside.jobs.iter().find(|one| one.id == job)?.what;
		let tallies = inside.mornings.iter().flatten();
		tallies
			.into_iter()
			.find(|tally| tally.job == job && tally.what == *what)
			.cloned()
	}

	/// The tasks that can't go on without the person, the one that has waited longest first.
	fn waiting(&self) -> Vec<TaskId> {
		let mut waiting: Vec<_> = self
			.data
			.world
			.tasks()
			.filter(|task| match task.state {
				TaskState::Waiting(Need::Answer | Need::Plan | Need::Review { .. }) => true,
				TaskState::Sent => {
					let read = self.pulls.pull(task.id);
					let read = read.and_then(|pull| pull.opened.as_ref()?.read.as_ref());
					read.is_some_and(|read| {
						let waits = Waits::of(read);
						waits != Waits::default()
					})
				}
				_ => false,
			})
			.map(|task| (task.changed_at, task.id))
			.collect();
		waiting.sort_by_key(|(at, id)| (*at, id.0));
		waiting.into_iter().map(|(_, id)| id).collect()
	}

	pub(super) fn tell_waiting(&mut self, bot: BotId, id: JobId, tally: &Tally, now: SystemTime) {
		let tasks = self.waiting();
		let run = Run {
			at: now,
			good: true,
			value: Some(Measure {
				amount: tasks.len() as f64,
				unit: String::new(),
			}),
		};
		let mut news = false;
		let mut job = None;
		self.change_job(bot, id, |kept| {
			news = !tasks.is_empty() && kept.is_news(&run);
			kept.runs.insert(0, run);
			kept.runs.truncate(super::Job::RUNS);
			job = Some((kept.view, kept.chart()));
		});
		let Some((view, chart)) = job.filter(|_| news) else {
			return;
		};
		let line = match tasks.len() {
			1 => tally.one.clone(),
			count => tally.many.replace("{n}", &count.to_string()),
		};
		let mut pieces = vec![Arc::new(Piece::Text(line.clone()))];
		match view {
			View::Card => pieces.extend(tasks.iter().map(|task| Arc::new(Piece::Task(*task)))),
			View::Chart => pieces.push(Arc::new(Piece::Chart(chart))),
			View::Sentence => {}
		}
		self.change_talk(bot, |said| {
			said.push(Arc::new(Said {
				at: now,
				what: What::Bot { pieces },
			}));
		});
		self.tell_talk(bot);
		let open = self.is_open(bot);
		let asks = self
			.inside(bot)
			.brings
			.as_ref()
			.is_some_and(|brings| brings.question.is_some());
		if !open && !asks {
			let brings = Brings {
				title: line.clone(),
				detail: String::new(),
				question: None,
				see: None,
				tasks: if view == View::Card {
					tasks
				} else {
					Vec::new()
				},
				at: now,
			};
			self.change_inside(bot, |inside| inside.brings = Some(brings));
		}
		// One that thinks or waits for an answer stays as it is.
		self.change_bot(bot, |bot| {
			if matches!(bot.state, BotState::Calm | BotState::News) {
				bot.state = if open { BotState::Calm } else { BotState::News };
				bot.last = line;
				bot.changed_at = now;
			}
		});
	}
}
