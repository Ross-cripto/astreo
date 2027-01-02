//! The way in for whoever thinks for the bots.

use std::{path::PathBuf, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{
	Ability, Browser, Line, Measure, Piece, Power, Run, Schedule, Snag, Tells, Verdict, View,
};
use crate::{
	Agent, BotId, JobId, LineId, NewAgent, Project, ProjectId, TaskId, Written,
	agent::Quota,
	browser::Page,
	engine::{Back, State},
	reach::Source,
};

/// Thinks for the bots.
pub trait Mind: Send + Sync {
	/// Gives a bot something to do. It is called from the engine's thread and must not wait: what
	/// comes of it is told to `voice`, from any thread, and ends with [`Heard::Done`] or
	/// [`Heard::Failed`]. A bot gets one turn at a time.
	fn think(&self, turn: Turn, voice: Voice);

	/// Stops what a bot is doing. Its turn ends as any other.
	fn stop(&self, _bot: BotId) {}

	/// The same, for what it answers in the conversation where the harness of a project is made.
	fn stop_in_harness(&self, _project: ProjectId) {}

	/// The person is looking at a bot, and may say something to it soon. `voice` has no turn.
	fn open(&self, _voice: Voice) {}

	/// The person looks at something else.
	fn leave(&self, _bot: BotId) {}

	/// A bot is gone, with all that was its own.
	fn forget(&self, _bot: BotId) {}

	/// Where the projects that begin by talking go, which is a folder of the person.
	fn projects(&self) -> Option<PathBuf> {
		None
	}

	/// Ends, and waits until nothing that it started is running.
	fn close(&self) {}
}

/// Something for a bot to do, with all it has to know about itself.
#[derive(Clone, Debug)]
pub struct Turn {
	pub bot: BotId,
	pub name: String,
	pub purpose: String,
	pub why: Why,
	/// The task of its own that it is doing, also while it goes on with what another bot answered.
	pub job: Option<JobId>,
	/// What the person, another bot or its own task says.
	pub text: Written,
	/// A bot wrote it, and the person only chose it.
	pub chosen: bool,
	/// Where what the person brought into it is.
	pub source: Source,
	/// It is asked in the conversation where the harness of this project is made.
	pub harness: Option<ProjectId>,
	/// What it may do. Saying so to the bot is a courtesy: [`Voice::may`] is what decides.
	pub abilities: Vec<Ability>,
	/// What is remembered about the person, its projects and by itself.
	pub memory: Vec<Arc<Line>>,
	/// Its projects, which are the folders its abilities talk about.
	pub projects: Vec<Arc<Project>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
	/// The person wrote it, or chose one of the answers.
	Person,
	/// It is time to do one of its tasks.
	Job(JobId),
	/// Another bot asks.
	Bot(BotId),
	/// Another bot answers what this one asked.
	Answer(BotId),
	/// The person gives back the browser that it needs to go on.
	Browser,
}

impl Why {
	/// It is part of what it speaks with the person, who waits for what it says.
	pub(crate) fn is_talk(&self) -> bool {
		matches!(self, Self::Person | Self::Answer(_) | Self::Browser)
	}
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
		/// The bot it would make. Only the one that comes with Astreo makes others.
		#[serde(default)]
		bot: Option<NewBot>,
		/// The agent for one job it would make, or change. Only that bot does this too.
		#[serde(default)]
		agent: Option<NewAgent>,
	},
	/// It asks to do something by itself from now on. Its words before this are the reason.
	Wants {
		title: String,
		only: String,
		power: Power,
		#[serde(default)]
		also: Vec<Power>,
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
	/// The tasks and the button of the card about this.
	About(Vec<TaskId>, Option<String>),
	/// What the task it is doing measured.
	Measured(Measure),
	/// What the task it is doing looks at is not as it should be.
	WentBad,
	/// It learnt something.
	Remember {
		text: String,
		/// It is how the person likes things, which is for all the bots and agents and not only for
		/// this one.
		of_person: bool,
		/// The line that it corrects.
		line: Option<LineId>,
	},
	/// The person asked it to do something from time to time.
	NewJob(NewJob),
	/// What it is called and what it is for, while the person is making it.
	AboutMe {
		name: String,
		purpose: String,
		sentence: String,
		/// What is not its thing, which it does not do nor ask for.
		#[serde(default)]
		never: Vec<Ability>,
	},
	/// Why what it does now is what it was let do it for.
	Because(String),
	/// It asks another bot, and its turn ends. The answer comes in another.
	AskBot {
		bot: BotId,
		about: String,
		text: String,
	},
	/// The page that its browser has open, each time it is going to do something in it.
	#[serde(skip)]
	Browser(Browser),
	/// It can't go on until the person gives its browser back.
	NeedsBrowser,
	/// It gives its browser to the person, for what only they do, and its turn ends. When they give it
	/// back, another one begins.
	GivesBrowser,
	/// Who it thinks with, and the name of the model, or nothing while it is not known.
	Model { agent: Agent, name: String },
	/// It has finished.
	Done,
	/// It could not finish.
	Failed(String),
	/// The same, for something the person can do something about.
	Stuck { why: Snag, detail: String },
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

/// A bot that another one makes for the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewBot {
	pub name: String,
	/// What it is for in a few words, and then in a sentence.
	pub purpose: String,
	pub sentence: String,
	/// The first thing it says.
	pub hello: String,
	#[serde(default)]
	pub abilities: Vec<Ability>,
	#[serde(default)]
	pub job: Option<NewJob>,
}

/// Where a mind tells what a bot says. It is of one turn.
#[derive(Clone)]
pub struct Voice {
	pub(crate) bot: BotId,
	/// What it says is for the conversation where the harness of this project is made.
	pub(crate) harness: Option<ProjectId>,
	pub(crate) turn: u64,
	pub(crate) back: Back,
}

impl Voice {
	/// Returns false when there is nobody to hear it and the bot should stop.
	pub fn tell(&self, heard: Heard) -> bool {
		let (bot, turn, harness) = (self.bot, self.turn, self.harness);
		self.back.apply(move |state| match harness {
			Some(project) => state.hear_of_harness(project, turn, heard),
			None => state.hear_bot(bot, turn, heard, SystemTime::now()),
		})
	}

	/// Asks whether the bot may do something now, and counts it as done if it may. It waits for the
	/// engine, so it is never called from its thread. Without an answer, it may not.
	pub fn may(&self, power: Power) -> Verdict {
		self.ask(move |state, bot| state.bot_may(bot, &power, SystemTime::now()))
			.unwrap_or(Verdict::No)
	}

	/// What [`may`](Self::may) would say, without doing it.
	pub fn could(&self, power: Power) -> Verdict {
		self.look(move |state, bot| state.bot_could(bot, &power, SystemTime::now()))
			.unwrap_or(Verdict::No)
	}

	/// Counts what it has just spent of an account, and notes what its agent said of it, also when
	/// its turn is over.
	pub(crate) fn spent(&self, agent: Agent, tokens: u64, quota: Option<Quota>) {
		let bot = self.bot;
		self.back
			.apply(move |state| state.bot_spent(bot, agent, tokens, quota));
	}

	/// Its browser has been closed, also when it has no turn.
	pub(crate) fn closed_browser(&self, page: Arc<Page>) {
		let bot = self.bot;
		self.back
			.apply(move |state| state.forget_browser(bot, &page));
	}

	/// Opens a task in a project, if the bot may. `text` is what its agent is asked, and its first
	/// line the title. `because` is the reason, which is needed when it was let only for something.
	/// Also never from the engine's thread.
	pub fn open_task(
		&self,
		project: ProjectId,
		text: String,
		because: String,
	) -> (Verdict, Option<TaskId>) {
		self.ask(move |state, bot| {
			state.bot_opens_task(bot, project, &text, &because, SystemTime::now())
		})
		.unwrap_or((Verdict::No, None))
	}

	/// Does something in the engine's thread and waits for what comes of it. A turn that was given
	/// up does nothing more, and gets nothing.
	pub(crate) fn ask<T: Send + 'static>(
		&self,
		ask: impl FnOnce(&mut State, BotId) -> T + Send + 'static,
	) -> Option<T> {
		let (bot, turn, harness) = (self.bot, self.turn, self.harness);
		self.wait(move |state| {
			let current = match harness {
				Some(project) => state.bots.is_harness_turn(project, turn),
				None => state.bots.is_turn(bot, turn),
			};
			current.then(|| ask(state, bot))
		})?
	}

	/// Reads what the engine has, also without a turn. It is none when the engine is gone.
	pub(crate) fn look<T: Send + 'static>(
		&self,
		look: impl FnOnce(&State, BotId) -> T + Send + 'static,
	) -> Option<T> {
		let bot = self.bot;
		self.wait(move |state| look(state, bot))
	}

	fn wait<T: Send + 'static>(
		&self,
		ask: impl FnOnce(&mut State) -> T + Send + 'static,
	) -> Option<T> {
		let (answer, answered) = std::sync::mpsc::channel();
		let aside = self.harness.is_some();
		self.back.apply(move |state| {
			state.bots.aside = aside;
			answer.send(ask(state)).ok();
			state.bots.aside = false;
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
