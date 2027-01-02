//! The bots: each has a name and a face, a purpose, what it may do, its own tasks, what it
//! remembers and one conversation with the person that never ends.
//!
//! What a bot says comes from a [`Mind`], through [`Voice`]. Everything here works the same with
//! any, and [`Engine::set_mind`](crate::Engine::set_mind) is the only place where one comes in.

mod ability;
mod about;
mod bring;
mod caps;
mod cards;
mod clock;
mod command;
mod hear;
mod in_harness;
mod job;
mod keep;
mod left;
mod lower;
mod memory;
mod mind;
mod mornings;
mod pause;
mod schedule;
mod state;
mod talk;
#[cfg(test)]
mod tests;
mod turn;
mod view;
mod words;

use std::{sync::Arc, time::SystemTime};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

pub(crate) use ability::is_never;
pub use ability::{Ability, Deed, Leave, Power, Verdict, may};
pub(crate) use bring::begins_with_yes;
pub use command::{BotCommand, JobChange};
pub use in_harness::Helping;
pub use job::{Job, Measure, Run, Tells, View};
pub use keep::Kept;
pub use lower::{Held, Hold};
pub(crate) use lower::{MOST_NEVER, projects_of};
pub use memory::{
	Fate, Keeps, Learnt, Line, Memory, MemoryChange, NotKept, Owner, Proposal, Room, Source,
};
#[cfg(any(test, feature = "sample"))]
pub use mind::Scripted;
pub use mind::{Heard, Mind, NewBot, NewJob, Turn, Voice, Why};
pub use mornings::{Morning, Tally};
pub use schedule::{Day, Days, Hour, Schedule};
pub(crate) use state::Bots;
pub use talk::{
	Asked, Chart, Choices, Did, Figure, Finding, Picture, Piece, Point, Request, Row, Said, Snag,
	Steps, Talk, What,
};

use crate::{
	Agent, BotId, BotShape, ProjectId, QuestionId, Role, TaskId, World,
	browser::{Hands, Page},
	reach::Beside,
};

/// What a bot is, besides its row in the sidebar, which is a [`Bot`](crate::Bot), and what it has
/// said, which is a [`Talk`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inside {
	pub made_at: SystemTime,
	/// Everything it is for, in a sentence. The [`Bot`](crate::Bot) has it in a few words.
	pub purpose: String,
	/// It is the bot Astreo comes with, which the person can't take away.
	pub helper: bool,
	/// The person is still deciding what it is for and how it looks.
	pub making: bool,
	/// It has said what it takes care of, so the next yes ends making it.
	pub(crate) introduced: bool,
	/// The person wants nothing of it for now. Its tasks have no next time.
	pub paused: bool,
	/// What the person said of what it may do. [`Self::all_abilities`] has what nobody had to say.
	pub abilities: Vec<Ability>,
	pub jobs: Vec<Arc<Job>>,
	/// The bots it has talked with, the last one first.
	pub friends: Vec<Friend>,
	/// What it has for the person, until they read it.
	pub brings: Option<Brings>,
	/// The commands it has run, the newest last.
	pub commands: Vec<Ran>,
	/// The name of its model, as people know it, once there is one.
	pub model: Option<String>,
	/// Whose that model is. It can be another than the one that was chosen, when that one can't.
	pub agent: Option<Agent>,
	/// What it thinks with, when the person chose it for this bot and not for all.
	pub role: Option<Role>,
	/// It has something to do and waits for others to end: only some can work at once.
	#[serde(skip)]
	pub queued: bool,
	/// Nobody keeps this: it is gone when Astreo closes.
	#[serde(skip)]
	pub browser: Option<Browser>,
	/// What it has done of what it may do, and when.
	pub(crate) done: Vec<(Power, SystemTime)>,
	/// What the person took back, and when.
	pub(crate) taken: Vec<(Power, SystemTime)>,
	/// The last id given to a task or a question of this bot.
	pub(crate) last: i64,
	/// The jobs of Ayudante that tell what waits, once they were given.
	pub mornings: Option<Vec<Tally>>,
}

impl Inside {
	/// The projects it can read.
	pub fn reads(&self, world: &World) -> Vec<ProjectId> {
		let abilities = self.all_abilities();
		let reads = |project: &ProjectId| {
			let power = Power::Read { project: *project };
			may(&abilities, &[], &[], &power) == Verdict::Yes
		};
		let all = world.projects.iter().map(|project| project.id);
		all.filter(reads).collect()
	}

	/// Whether it may do something now. `once` is what the person has just said yes to for one time.
	fn may(&self, once: Option<&Power>, power: &Power, now: SystemTime) -> Verdict {
		let (abilities, today) = (self.all_abilities(), self.today(now));
		let verdict = may(
			&abilities,
			once.map_or(&[], std::slice::from_ref),
			&today,
			power,
		);
		// What it runs in a project reads all of it.
		let Power::Run { project } = *power else {
			return verdict;
		};
		let read = Power::Read { project };
		match may(&abilities, &[], &today, &read) {
			_ if ability::is_never(&abilities, &read) => Verdict::No,
			Verdict::Ask if once != Some(power) => verdict.most_careful(Verdict::Ask),
			_ => verdict,
		}
	}

	/// What it has done since midnight of what it may do.
	fn today(&self, now: SystemTime) -> Vec<Power> {
		let day = |at: SystemTime| DateTime::<Local>::from(at).date_naive();
		let today = self.done.iter().filter(|(_, at)| day(*at) == day(now));
		today.map(|(power, _)| power.clone()).collect()
	}

	/// Whose files can be brought into what is said to it: with several projects, a path says
	/// nothing of which one it is in.
	pub fn beside(&self, world: &World) -> Beside {
		match self.reads(world)[..] {
			[project] => Beside::Project(project),
			_ => Beside::Nothing,
		}
	}
}

impl Default for Inside {
	fn default() -> Self {
		Self {
			made_at: SystemTime::UNIX_EPOCH,
			purpose: String::new(),
			helper: false,
			making: false,
			introduced: false,
			paused: false,
			abilities: Vec::new(),
			jobs: Vec::new(),
			friends: Vec::new(),
			brings: None,
			commands: Vec::new(),
			model: None,
			agent: None,
			role: None,
			queued: false,
			browser: None,
			done: Vec::new(),
			mornings: None,
			taken: Vec::new(),
			last: 0,
		}
	}
}

/// What a bot comes to tell, in two lines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brings {
	pub title: String,
	pub detail: String,
	/// The question it waits for, with its answers.
	pub question: Option<(QuestionId, Vec<String>)>,
	/// What there is to see in its conversation, in two or three words.
	pub see: Option<String>,
	/// The tasks it talks about.
	pub tasks: Vec<TaskId>,
	pub at: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Friend {
	pub bot: BotId,
	pub about: String,
	pub at: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ran {
	pub line: String,
	pub good: bool,
	pub at: SystemTime,
}

/// The browser of a bot, while it is open.
#[derive(Clone, Debug)]
pub struct Browser {
	pub page: Arc<Page>,
	pub control: Control,
	/// The bot needs it, and goes on when the person gives it back.
	pub(crate) awaited: bool,
	/// Where it was when the person gave it back.
	pub(crate) left_in: Option<String>,
}

impl Browser {
	pub fn new(page: Arc<Page>) -> Self {
		Self {
			control: match page.hands() {
				Hands::Bot => Control::Bot,
				Hands::Person => Control::Person,
			},
			page,
			awaited: false,
			left_in: None,
		}
	}
}

/// What the page shows is told by the page itself.
impl PartialEq for Browser {
	fn eq(&self, other: &Self) -> bool {
		let all = |it: &Self| (it.control, it.awaited, it.left_in.clone());
		Arc::ptr_eq(&self.page, &other.page) && all(self) == all(other)
	}
}

/// Who moves the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
	#[default]
	Bot,
	Person,
}

/// Where the person moves a browser to, without touching the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Go {
	Back,
	Forward,
	Reload,
}

/// How a bot looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
	pub shape: BotShape,
	/// As 0xRRGGBB.
	pub color: u32,
}

impl Face {
	/// The ones of the first bots. After them, each new one takes what fewest have.
	const FIRST: [(BotShape, u32); 8] = [
		(BotShape::Cloud, 0xbb5fd6),
		(BotShape::Hexagon, 0xee5f9f),
		(BotShape::Peak, 0xe3ab2f),
		(BotShape::Drop, 0x38a3ea),
		(BotShape::Capsule, 0x45b07f),
		(BotShape::Egg, 0xe8824a),
		(BotShape::Box, 0x858b99),
		(BotShape::Ball, 0xededed),
	];
}
