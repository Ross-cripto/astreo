//! The tasks of a bot, which it does by itself when their time comes.

use std::{sync::Arc, time::SystemTime};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::{Chart, NewJob, Piece, Point, Schedule, Why, state::With, view, words::one_line};
use crate::{BotId, JobId, Written, engine::State};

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

impl State {
	/// Writes down how a task went, and says whether the person has to hear about it.
	pub(super) fn end_job(&mut self, bot: BotId, id: JobId, now: SystemTime) -> bool {
		let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
		let run = Run {
			at: now,
			good: !turn.with.bad,
			value: turn.with.measured.take(),
		};
		let asks = turn.asks;
		let mut news = asks;
		let mut chart = None;
		let measured = run.value.is_some();
		self.change_job(bot, id, |job| {
			news |= job.is_news(&run);
			job.runs.insert(0, run);
			job.runs.truncate(Job::RUNS);
			if job.view == View::Chart && measured {
				chart = Some(job.chart());
			}
		});
		if let Some(chart) = chart {
			let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
			turn.pieces.push(Arc::new(Piece::Chart(chart)));
		}
		self.cut_to_view(bot, id);
		news
	}

	pub(super) fn cut_to_view(&mut self, bot: BotId, id: JobId) {
		let inside = self.inside(bot);
		let Some(job) = inside.jobs.iter().find(|job| job.id == id) else {
			return;
		};
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			view::cut(&mut turn.pieces, job.view, turn.asks, &mut turn.brings);
		}
	}

	pub(super) fn add_job(&mut self, bot: BotId, new: NewJob, now: SystemTime) -> bool {
		if new.name.trim().is_empty() {
			return false;
		}
		self.change_inside(bot, |inside| {
			inside.last += 1;
			let mut job = Job {
				id: JobId(inside.last),
				name: one_line(&new.name),
				what: new.what,
				when: new.when,
				view: new.view,
				tells: new.tells,
				on: true,
				next: None,
				runs: new.runs,
			};
			job.runs.truncate(Job::RUNS);
			job.next = next(&job, now).filter(|_| !inside.paused);
			inside.jobs.push(Arc::new(job));
		});
		self.set_clock();
		true
	}

	pub(super) fn change_job(&mut self, bot: BotId, id: JobId, change: impl FnOnce(&mut Job)) {
		self.change_inside(bot, |inside| {
			if let Some(job) = inside.jobs.iter_mut().find(|job| job.id == id) {
				let job = Arc::make_mut(job);
				change(job);
				job.next = job.next.filter(|_| !inside.paused);
			}
		});
		self.set_clock();
	}

	pub(super) fn run_job(&mut self, bot: BotId, id: JobId) {
		if let Some(tally) = self.tally_of(bot, id) {
			let now = SystemTime::now();
			return self.tell_waiting(bot, id, &tally, now);
		}
		// One that takes longer than what is between its times is not done twice at once.
		if self.bots.is_at_job(bot, id) {
			return;
		}
		if let Some((why, text, with)) = self.job_turn(bot, id) {
			self.give_turn_with(bot, why, text, with);
		}
	}

	pub(super) fn job_turn(&self, bot: BotId, id: JobId) -> Option<(Why, Written, With)> {
		let inside = self.inside(bot);
		let job = inside.jobs.iter().find(|job| job.id == id)?;
		let with = With {
			job: Some(id),
			..With::default()
		};
		Some((Why::Job(id), job.what.as_str().into(), with))
	}

	/// Does what is due, once each however many times it was missed.
	pub(super) fn run_due(&mut self, now: SystemTime) {
		if let Some(clock) = &mut self.bots.clock {
			clock.rang();
		}
		let due: Vec<(BotId, JobId)> = self
			.data
			.world
			.bots
			.iter()
			.flat_map(|bot| {
				let inside = self.inside(bot.id);
				let due = inside
					.jobs
					.iter()
					.filter(|job| job.on && job.next.is_some_and(|at| at <= now));
				due.map(|job| (bot.id, job.id)).collect::<Vec<_>>()
			})
			.collect();
		for (bot, id) in due {
			if self.bots.mind.is_none() && self.tally_of(bot, id).is_none() {
				continue;
			}
			self.change_job(bot, id, |job| job.next = next(job, now));
			self.run_job(bot, id);
		}
		self.set_clock();
	}

	/// With nobody to do them, the tasks wait until there is.
	pub(super) fn set_clock(&mut self) {
		let thinks = self.bots.mind.is_some();
		let next = self
			.data
			.bots
			.insides
			.iter()
			.flat_map(|(bot, inside)| inside.jobs.iter().map(|job| (*bot, job)))
			.filter(|(bot, job)| job.on && (thinks || self.tally_of(*bot, job.id).is_some()))
			.filter_map(|(_, job)| job.next)
			.min();
		if let Some(clock) = &mut self.bots.clock {
			clock.set(next);
		}
	}
}

impl Job {
	/// The last two weeks of something it does each day, or as many times of what it does more often.
	const SHOWN: usize = 14;

	pub fn chart(&self) -> Chart {
		let points = self.runs.iter().take(Self::SHOWN).filter_map(|run| {
			Some(Point {
				at: run.at,
				value: run.value.clone()?,
			})
		});
		let mut points: Vec<_> = points.collect();
		points.reverse();
		Chart {
			title: self.name.clone(),
			points,
			limit: match &self.tells {
				Tells::Over(limit) => Some(limit.clone()),
				_ => None,
			},
		}
	}
}

pub(super) fn next(job: &Job, after: SystemTime) -> Option<SystemTime> {
	let after = DateTime::<Local>::from(after);
	job.when.next(&after).map(SystemTime::from)
}
