//! What is said between the person and a bot.

use std::{path::PathBuf, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{Measure, NewBot, NewJob, Power};
use crate::{
	Agent, BotId, CodeLine, NewAgent, ProjectId, QuestionId, SpecialistId, TaskId, Written,
	agent::Trouble,
	others::{Adding, Upload},
	reach::{Found, hand},
};

/// Everything a bot and the person have said, from the first day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Talk {
	pub said: Vec<Arc<Said>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
	pub at: SystemTime,
	pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
	Person {
		text: Written,
		/// It is one of the answers to choose from, which the bot wrote and not the person.
		#[serde(default)]
		chosen: bool,
	},
	/// What it said in one go: words, and what it showed between them.
	Bot { pieces: Vec<Arc<Piece>> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Piece {
	Text(String),
	/// What it did, told in a line that opens.
	Steps(Steps),
	/// What it talked about with another bot.
	Asked(Asked),
	/// A failure it found in the code of a project.
	Finding(Finding),
	/// A task it opened in a project.
	Task(TaskId),
	/// Why it did what it was let do only for something.
	Because(String),
	/// The person wants one more project, and it asks them which.
	NewProject,
	/// The person wants an agent for one job, or something else of one that it made, and it asks them
	/// what.
	NewAgent {
		changes: Option<SpecialistId>,
	},
	/// A project of others that it brings, as it is now.
	Adding(Adding),
	/// A project that goes up to the account of the person, as it is now.
	Upload(Upload),
	/// A folder that it made a project. `empty` is when there was nothing in it.
	Project {
		project: ProjectId,
		empty: bool,
	},
	/// Things to choose from, each with its price or another figure.
	Rows(Vec<Row>),
	Chart(Chart),
	/// Pictures side by side, each with what it is.
	Pictures {
		title: String,
		figures: Vec<Figure>,
	},
	/// Its browser as it is now. There is one, so only the last of these is alive.
	Browser(Steps),
	/// It made a task of its own.
	NewJob(String),
	/// It will remember this.
	Remembers(String),
	/// It waits for the person to choose.
	Question(Choices),
	/// It asks to be let to do something by itself.
	Wants(Request),
	/// It could not go on. `detail` is what went wrong, for a log.
	Trouble {
		#[serde(default)]
		why: Snag,
		detail: String,
	},
}

/// What keeps a bot from going on, for the window to say it and to give a way out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Snag {
	#[default]
	Other,
	/// Nobody is signed in to the agent it thinks with.
	SignedOut {
		agent: Agent,
	},
	/// The agent it thinks with is not in this computer, or it is too old.
	Missing {
		agent: Agent,
	},
	/// Its account gives no more until it renews: all of its plan is used, or only what the person
	/// lets be used.
	NoQuota {
		agent: Agent,
		renews_at: Option<SystemTime>,
		used_up: bool,
	},
	Offline {
		agent: Agent,
	},
	/// The company of the agent is answering too many people.
	Busy {
		agent: Agent,
	},
	/// Anything else that an agent stops with.
	Stopped {
		agent: Agent,
		trouble: Trouble,
	},
	/// The agent is there, and what Astreo speaks to it with could not be made ready.
	NotReady {
		agent: Agent,
	},
	/// It can't be closed in, and no agent runs without that. `tool` has to be installed for it.
	NoWall {
		tool: Option<String>,
	},
	/// Astreo was closed before it ended.
	Cut,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Steps {
	pub did: Vec<Did>,
}

impl Steps {
	pub fn seconds(&self) -> f32 {
		self.did.iter().map(|did| did.seconds).sum()
	}
}

/// Something a bot did, in the person's words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Did {
	pub text: String,
	pub seconds: f32,
	/// The command it ran for it, as it was run.
	pub command: Option<String>,
	pub good: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asked {
	pub bot: BotId,
	/// Who said each thing, and what.
	pub said: Vec<(BotId, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
	pub title: String,
	pub detail: String,
	/// It had not happened before.
	pub new: bool,
	/// The lines around it, all of one file.
	pub lines: Vec<CodeLine>,
	/// The number of the line that fails.
	pub fails: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
	pub title: String,
	/// What makes it better than the others.
	pub best: Option<String>,
	pub detail: String,
	pub value: String,
	/// A page to open.
	pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chart {
	pub title: String,
	/// From the oldest to the newest.
	pub points: Vec<Point>,
	/// Over this it is bad.
	pub limit: Option<Measure>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
	pub at: SystemTime,
	pub value: Measure,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
	pub picture: Picture,
	pub text: String,
	pub project: Option<ProjectId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
	File(PathBuf),
	/// A PNG or a JPEG.
	Bytes(#[serde(with = "as_base64")] Arc<[u8]>),
}

mod as_base64 {
	use std::sync::Arc;

	use base64::{Engine, prelude::BASE64_STANDARD};
	use serde::{Deserialize, Deserializer, Serializer, de::Error};

	pub fn serialize<S: Serializer>(bytes: &Arc<[u8]>, serializer: S) -> Result<S::Ok, S::Error> {
		serializer.serialize_str(&BASE64_STANDARD.encode(bytes))
	}

	pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<[u8]>, D::Error> {
		let text = String::deserialize(from)?;
		let bytes = BASE64_STANDARD.decode(text).map_err(D::Error::custom)?;
		Ok(bytes.into())
	}
}

/// Answers to choose from. The first one says yes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choices {
	pub id: QuestionId,
	pub options: Vec<String>,
	/// What a yes lets it do, this time alone.
	pub power: Option<Power>,
	/// The task a yes gives it, whose time the person can change before they answer.
	pub job: Option<NewJob>,
	/// The bot a yes makes.
	#[serde(default)]
	pub bot: Option<NewBot>,
	/// The agent for one job that a yes makes or changes.
	#[serde(default)]
	pub agent: Option<NewAgent>,
	/// What the person answered, or nothing when they went on with something else.
	pub answer: Option<String>,
}

/// A bot asks to be let to do something without asking each time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
	pub id: QuestionId,
	pub title: String,
	/// What it would be only for.
	pub only: String,
	pub power: Power,
	/// What goes with it, such as the other projects it would read.
	#[serde(default)]
	pub also: Vec<Power>,
	/// How many times in a day, which the person can change before they answer.
	pub per_day: Option<u32>,
	/// How to say yes and no. Without them the window has its own words.
	pub options: Option<(String, String)>,
	pub given: Option<bool>,
}

impl Said {
	/// The question or the request in it that waits for the person.
	pub fn waits(&self) -> Option<QuestionId> {
		let What::Bot { pieces } = &self.what else {
			return None;
		};
		pieces.iter().find_map(|piece| match &**piece {
			Piece::Question(question) if question.answer.is_none() => Some(question.id),
			Piece::Wants(request) if request.given.is_none() => Some(request.id),
			_ => None,
		})
	}

	/// Why it could not go on, if it says so.
	pub fn trouble(&self) -> Option<&Snag> {
		let What::Bot { pieces } = &self.what else {
			return None;
		};
		pieces.iter().find_map(|piece| match &**piece {
			Piece::Trouble { why, .. } => Some(why),
			_ => None,
		})
	}

	/// The words of a bot, without what it showed.
	pub fn words(&self) -> String {
		self.what.words()
	}
}

impl Talk {
	/// Where it says why it could not go on, while that can be done again: until something else is said,
	/// or until the person says something when it was cut, as the tasks of the bot go on by themselves.
	pub fn stopped_at(&self) -> Option<usize> {
		let mut said = self.said.iter().enumerate().rev();
		if let Some((at, last)) = said.next()
			&& last.trouble().is_some()
		{
			return Some(at);
		}
		let said = self.said.iter().enumerate().rev();
		let mut since = said.take_while(|(_, said)| matches!(said.what, What::Bot { .. }));
		let cut = since.find(|(_, said)| said.trouble() == Some(&Snag::Cut));
		cut.map(|(at, _)| at)
	}
}

impl What {
	pub(super) fn words(&self) -> String {
		match self {
			What::Person { text, .. } => hand(text, |_| Found::Named).text,
			What::Bot { pieces } => {
				let texts = pieces.iter().filter_map(|piece| match &**piece {
					Piece::Text(text) => Some(text.as_str()),
					_ => None,
				});
				texts.collect::<Vec<_>>().join("\n")
			}
		}
	}
}
