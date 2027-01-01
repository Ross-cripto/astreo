//! The way in for whoever thinks for the bots.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{
	Ability, Browser, Go, Line, Measure, Piece, Power, Run, Schedule, Tells, Verdict, View,
};
use crate::{
	BotId, JobId, Project, ProjectId,
	engine::{Back, State},
};

/// Thinks for the bots.
pub trait Mind: Send + Sync {
	/// Gives a bot something to do. It is called from the engine's thread and must not wait: what
	/// comes of it is told to `voice`, from any thread, and ends with [`Heard::Done`] or
	/// [`Heard::Failed`]. A bot gets one turn at a time.
	fn think(&self, turn: Turn, voice: Voice);

	/// Stops what a bot is doing. Its turn ends as any other.
	fn stop(&self, _bot: BotId) {}

	/// Gives the person the browser of a bot, or the bot its browser back.
	fn control(&self, _bot: BotId, _person: bool) {}

	/// Moves the browser of a bot for the person, who has the control of it.
	fn go(&self, _bot: BotId, _to: Go) {}
}

/// Something for a bot to do, with all it has to know about itself.
#[derive(Clone, Debug)]
pub struct Turn {
	pub bot: BotId,
	pub name: String,
	pub purpose: String,
	pub why: Why,
	/// What the person, another bot or its own task says.
	pub text: String,
	/// What it may do. Saying so to the bot is a courtesy: [`Voice::may`] is what decides.
	pub abilities: Vec<Ability>,
	/// What is remembered about the person, its projects and by itself.
	pub memory: Vec<Arc<Line>>,
	/// Its projects, which are the folders its abilities talk about.
	pub projects: Vec<Arc<Project>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
	/// The person wrote it, or chose one of the answers.
	Person,
	/// It is time to do one of its tasks.
	Job(JobId),
	/// Another bot asks.
	Bot(BotId),
	/// Another bot answers what this one asked.
	Answer(BotId),
}

/// What a bot says back. Each can be written as JSON, for the tools a model is given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Heard {
	/// The next words of what it is saying.
	Text(String),
	/// What it is at, in three or four words.
	Doing(String),
	/// Something it has done. With a command, it is the one it ran for it.
	Did {
		text: String,
		seconds: f32,
		#[serde(default)]
		command: Option<String>,
		#[serde(default = "yes")]
		good: bool,
	},
	/// Something that is better seen than read: a [`Piece::Finding`], a [`Piece::Rows`], a
	/// [`Piece::Chart`] or a [`Piece::Pictures`]. Of the others only the engine knows.
	Show(Piece),
	/// It asks, and its turn ends. The first answer says yes, and lets it do `power` once if it is
	/// something it asks before doing. What it has no ability for, it has to want first.
	Question {
		options: Vec<String>,
		#[serde(default)]
		power: Option<Power>,
		/// What it would do from now on.
		#[serde(default)]
		job: Option<NewJob>,
	},
	/// It asks to do something by itself from now on. Its words before this are the reason.
	Wants {
		title: String,
		only: String,
		power: Power,
		#[serde(default)]
		per_day: Option<u32>,
		#[serde(default)]
		options: Option<(String, String)>,
	},
	/// How to say what it has for the person, when its first words are not enough.
	Brings {
		title: String,
		#[serde(default)]
		detail: String,
		#[serde(default)]
		see: Option<String>,
	},
	/// What the task it is doing measured.
	Measured(Measure),
	/// It learnt something.
	Remember(String),
	/// The person asked it to do something from time to time.
	NewJob(NewJob),
	/// What it is called and what it is for, while the person is making it.
	AboutMe {
		name: String,
		purpose: String,
		sentence: String,
	},
	/// It asks another bot, and its turn ends. The answer comes in another.
	AskBot {
		bot: BotId,
		about: String,
		text: String,
	},
	/// Its browser, each time it changes, or nothing once it is closed.
	#[serde(skip)]
	Browser(Option<Browser>),
	/// The name of its model.
	Model(String),
	/// It has finished.
	Done,
	/// It could not finish.
	Failed(String),
}

fn yes() -> bool {
	true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewJob {
	pub name: String,
	pub what: String,
	pub when: Schedule,
	#[serde(default)]
	pub view: View,
	#[serde(default)]
	pub tells: Tells,
	/// The times it was done before it was a task, if they are known.
	#[serde(default)]
	pub runs: Vec<Run>,
}

/// Where a mind tells what a bot says. It is of one turn.
#[derive(Clone)]
pub struct Voice {
	pub(super) bot: BotId,
	pub(super) turn: u64,
	pub(super) back: Back,
}

impl Voice {
	/// Returns false when there is nobody to hear it and the bot should stop.
	pub fn tell(&self, heard: Heard) -> bool {
		let (bot, turn) = (self.bot, self.turn);
		self.back
			.apply(move |state| state.hear_bot(bot, turn, heard, SystemTime::now()))
	}

	/// Asks whether the bot may do something now, and counts it as done if it may. It waits for the
	/// engine, so it is never called from its thread. Without an answer, it may not.
	pub fn may(&self, power: Power) -> Verdict {
		self.ask(move |state, bot| state.bot_may(bot, &power, SystemTime::now()))
			.unwrap_or(Verdict::No)
	}

	/// Opens a task in a project, if the bot may. Also never from the engine's thread.
	pub fn open_task(&self, project: ProjectId, title: String) -> Verdict {
		self.ask(move |state, bot| state.bot_opens_task(bot, project, &title, SystemTime::now()))
			.unwrap_or(Verdict::No)
	}

	fn ask<T: Send + 'static>(
		&self,
		ask: impl FnOnce(&mut State, BotId) -> T + Send + 'static,
	) -> Option<T> {
		let (answer, answered) = std::sync::mpsc::channel();
		let (bot, turn) = (self.bot, self.turn);
		self.back.apply(move |state| {
			// A turn that was given up may not do anything more.
			if state.bots.is_turn(bot, turn) {
				answer.send(ask(state, bot)).ok();
			}
		});
		answered.recv().ok()
	}
}

/// Says what it was told to say, for the tests and the app with the data of the design.
#[cfg(any(test, feature = "sample"))]
pub struct Scripted {
	lines: std::sync::Mutex<std::collections::VecDeque<Vec<Heard>>>,
	turns: async_channel::Sender<Turn>,
	pause: std::time::Duration,
}

#[cfg(any(test, feature = "sample"))]
impl Scripted {
	/// Each of `lines` is what comes of one turn, and after the last one it says nothing. The turns
	/// it was given come out of the channel.
	pub fn new(
		lines: impl IntoIterator<Item = Vec<Heard>>,
		pause: std::time::Duration,
	) -> (Self, async_channel::Receiver<Turn>) {
		let (turns, given) = async_channel::unbounded();
		let lines = std::sync::Mutex::new(lines.into_iter().collect());
		(
			Self {
				lines,
				turns,
				pause,
			},
			given,
		)
	}
}

#[cfg(any(test, feature = "sample"))]
impl Mind for Scripted {
	fn think(&self, turn: Turn, voice: Voice) {
		let lines = self
			.lines
			.lock()
			.ok()
			.and_then(|mut lines| lines.pop_front());
		self.turns.try_send(turn).ok();
		let pause = self.pause;
		std::thread::spawn(move || {
			for heard in lines.into_iter().flatten().chain([Heard::Done]) {
				std::thread::sleep(pause);
				if !voice.tell(heard) {
					return;
				}
			}
		});
	}
}
