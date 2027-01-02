use std::{path::PathBuf, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{BotId, ProjectId, TaskId};

/// What the sidebar shows: every project with its open tasks, and every bot.
///
/// What is inside a task travels apart, in its [`Conversation`](crate::Conversation) and its
/// [`Changes`](crate::Changes), so a word an agent writes does not copy this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct World {
	pub projects: Vec<Arc<Project>>,
	pub bots: Vec<Arc<Bot>>,
	/// The last one that was removed, while it can come back.
	#[serde(default)]
	pub removed: Option<Arc<Project>>,
}

impl World {
	pub fn project(&self, id: ProjectId) -> Option<&Arc<Project>> {
		self.projects.iter().find(|project| project.id == id)
	}

	pub fn task(&self, id: TaskId) -> Option<&Arc<Task>> {
		self.tasks().find(|task| task.id == id)
	}

	pub fn bot(&self, id: BotId) -> Option<&Arc<Bot>> {
		self.bots.iter().find(|bot| bot.id == id)
	}

	pub fn tasks(&self) -> impl Iterator<Item = &Arc<Task>> {
		self.projects.iter().flat_map(|project| &project.tasks)
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
	pub id: ProjectId,
	pub name: String,
	pub path: PathBuf,
	pub look: Look,
	pub origin: Origin,
	/// There is no folder at `path` now. The project is kept: it may come back.
	#[serde(default)]
	pub missing: bool,
	/// The folder is a git repository.
	#[serde(default)]
	pub git: bool,
	/// The open ones, in the order they are shown.
	pub tasks: Vec<Arc<Task>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
	#[default]
	Own,
	/// Code of other people, which only runs inside a box.
	Others,
}

/// The square that stands for a project: a drawing over two colours, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
	pub drawing: Drawing,
	pub top: u32,
	pub bottom: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawing {
	Pot,
	Bag,
	Calendar,
	Picture,
	Stroke,
	Plant,
	Notebook,
	Clock,
}

impl Look {
	pub const ALL: [Self; 8] = [
		Self {
			drawing: Drawing::Pot,
			top: 0x4a9c66,
			bottom: 0x2f7a4a,
		},
		Self {
			drawing: Drawing::Bag,
			top: 0x5b86e0,
			bottom: 0x3a62bd,
		},
		Self {
			drawing: Drawing::Calendar,
			top: 0x9a75dc,
			bottom: 0x7450b8,
		},
		Self {
			drawing: Drawing::Picture,
			top: 0x7d8494,
			bottom: 0x5a606e,
		},
		Self {
			drawing: Drawing::Stroke,
			top: 0xdd8350,
			bottom: 0xb25c2c,
		},
		Self {
			drawing: Drawing::Plant,
			top: 0x62a84f,
			bottom: 0x3f7d33,
		},
		Self {
			drawing: Drawing::Notebook,
			top: 0xc99a3a,
			bottom: 0x9a7220,
		},
		Self {
			drawing: Drawing::Clock,
			top: 0x3fa3a0,
			bottom: 0x267a78,
		},
	];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
	#[default]
	Claude,
	Codex,
	Cursor,
}

impl Agent {
	pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Cursor];

	/// What its program is called, which is what gets installed and signed in to.
	pub fn program(self) -> &'static str {
		match self {
			Self::Claude => "Claude Code",
			Self::Codex => "Codex",
			Self::Cursor => "Cursor",
		}
	}
}

impl Origin {
	/// Whether an agent can work in its projects. Codex reads and writes through its shell, and where the
	/// code is of others there is none at the side of its sign-in.
	pub fn takes(self, agent: Agent) -> bool {
		self == Self::Own || agent == Agent::Claude
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
	pub id: TaskId,
	pub project: ProjectId,
	pub title: String,
	pub agent: Agent,
	pub state: TaskState,
	/// When it got to its state.
	pub changed_at: SystemTime,
	pub branch: Option<String>,
}

/// How a task is. It is always in one, and each says what the person can do next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
	/// The agent is at it. `doing` is what it says it is doing.
	Working {
		doing: String,
	},
	/// It can't go on without the person.
	Waiting(Need),
	Paused,
	/// Its pull request is out and nobody has answered.
	Sent,
	Done,
}

/// What a task needs from the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
	Answer,
	/// The plan, read and approved.
	Plan,
	/// It is ready to read, maybe with something the agent wants to know.
	Review {
		question: bool,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bot {
	pub id: BotId,
	pub name: String,
	/// What it takes care of.
	pub purpose: String,
	pub shape: BotShape,
	/// As 0xRRGGBB.
	pub color: u32,
	pub state: BotState,
	/// Its last words, or what it is doing.
	pub last: String,
	pub changed_at: SystemTime,
	/// It has its own row in the sidebar.
	pub pinned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotShape {
	Ball,
	Hexagon,
	Drop,
	Cloud,
	Capsule,
	Peak,
	Box,
	Egg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotState {
	#[default]
	Calm,
	/// It said something the person has not read.
	News,
	/// It needs the person.
	Waiting,
	Working,
	Paused,
}
