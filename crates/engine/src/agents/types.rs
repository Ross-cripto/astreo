use std::{path::PathBuf, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::When;
use crate::{Agent, BotShape, Called, Look, ProjectId, Said};

#[derive(
	Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(transparent)]
pub struct SpecialistId(pub i64);

/// The agents that come with the app. What each one is called is in the words of the window: here it
/// is its job, which is how it is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Included {
	Reviewer,
	Security,
	Interface,
	Tests,
	Documentation,
	Performance,
	Loupe,
	Tribunal,
	Archivist,
	Lockpick,
	Deadbolt,
	Contrast,
	Proofreader,
}

impl Included {
	pub const ALL: [Self; 13] = [
		Self::Reviewer,
		Self::Security,
		Self::Interface,
		Self::Tests,
		Self::Documentation,
		Self::Performance,
		Self::Loupe,
		Self::Tribunal,
		Self::Archivist,
		Self::Lockpick,
		Self::Deadbolt,
		Self::Contrast,
		Self::Proofreader,
	];

	/// In English and in Spanish. They are here and not with the other words because nobody can make
	/// another agent with one of them, whatever the language was then.
	pub const fn names(self) -> [&'static str; 2] {
		match self {
			Self::Reviewer => ["Reviewer", "Revisor"],
			Self::Security => ["Security", "Seguridad"],
			Self::Interface => ["Interface", "Interfaz"],
			Self::Tests => ["Taster", "Catador"],
			Self::Documentation => ["Wording", "Textos"],
			Self::Performance => ["Stopwatch", "Cronómetro"],
			Self::Loupe => ["Loupe", "Lupa"],
			Self::Tribunal => ["Tribunal", "Tribunal"],
			Self::Archivist => ["Archivist", "Archivero"],
			Self::Lockpick => ["Lockpick", "Ganzúa"],
			Self::Deadbolt => ["Deadbolt", "Cerrojo"],
			Self::Contrast => ["Contrast", "Contraste"],
			Self::Proofreader => ["Proofreader", "Corrector"],
		}
	}

	pub(crate) fn name(self) -> &'static str {
		self.names()[0]
	}
}

/// What an agent is called and what it does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Title {
	Included(Included),
	Own {
		name: String,
		summary: String,
		/// A longer line for where there is room.
		#[serde(default)]
		pitch: Option<String>,
	},
}

/// How its bot looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
	pub shape: BotShape,
	/// As 0xRRGGBB.
	pub color: u32,
}

/// What an agent is told and what it asks to use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manual {
	pub instructions: String,
	pub model: Option<String>,
	/// The tools it names. `None` when it names none, which asks for all.
	pub tools: Option<Vec<String>>,
	pub read_only: bool,
}

impl Manual {
	/// It says what it sees and changes no file.
	pub fn only_looks(&self) -> bool {
		const WRITES: [&str; 4] = ["Edit", "MultiEdit", "NotebookEdit", "Write"];
		let writes = |tools: &Vec<String>| tools.iter().any(|tool| WRITES.contains(&&**tool));
		self.read_only || self.tools.as_ref().is_some_and(|tools| !writes(tools))
	}

	/// It can ask for a shell.
	pub(crate) fn runs(&self) -> bool {
		let shell = |tools: &Vec<String>| tools.iter().any(|tool| tool.starts_with("Bash"));
		self.tools.as_ref().is_none_or(shell)
	}

	/// What it is held to while it works. Nothing for one that writes, which has what the task has.
	pub(crate) fn touches(&self) -> Vec<Touch> {
		if !self.only_looks() {
			return Vec::new();
		}
		let all = [
			Touch::ReadsCode,
			Touch::ChangesNothing,
			Touch::RunsTests,
			Touch::StaysOffline,
		];
		let held = |touch: &Touch| *touch != Touch::RunsTests || self.runs();
		all.into_iter().filter(held).collect()
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Machine {
	Mac,
	Pc,
}

impl Machine {
	pub const HERE: Self = if cfg!(target_os = "macos") {
		Self::Mac
	} else {
		Self::Pc
	};
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
	Included,
	Found {
		tool: Agent,
		path: PathBuf,
		/// The path as it is shown, from `~` or from the project.
		shown: String,
		machine: Machine,
	},
	/// The bot of Astreo made it for the person. What it is told is only in its manual.
	Made,
}

/// An agent the person uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Specialist {
	/// 0 until it is saved.
	#[serde(default)]
	pub id: SpecialistId,
	pub title: Title,
	pub face: Face,
	pub manual: Manual,
	pub source: Source,
	/// The agent of the market it is the same as.
	#[serde(default)]
	pub listing: Option<String>,
	/// When it comes, if the person chose it. [`Specialist::when`] says it for all.
	#[serde(default)]
	pub when: Option<When>,
	/// In how many tasks it has looked. Nothing while it has not.
	#[serde(default)]
	pub uses: Option<u32>,
	/// The task where it is now, and since when.
	#[serde(default)]
	pub doing: Option<(String, SystemTime)>,
}

impl Specialist {
	/// Its name for other agents. People read [`Called::included`] in their language.
	pub(crate) fn name(&self) -> &str {
		match &self.title {
			Title::Included(which) => which.name(),
			Title::Own { name, .. } => name,
		}
	}

	/// What it said, with its face, for a conversation.
	pub(crate) fn says(&self, said: Vec<Said>) -> Called {
		Called {
			name: self.name().to_owned(),
			included: self.included(),
			shape: self.face.shape,
			color: self.face.color,
			said,
		}
	}

	pub(crate) fn included(&self) -> Option<Included> {
		match self.title {
			Title::Included(which) => Some(which),
			Title::Own { .. } => None,
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Section {
	/// Nothing breaks.
	Unbroken,
	/// Nobody gets in.
	Safe,
	/// It is a pleasure to use.
	Pleasant,
}

/// Something an agent may or may not do while it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Touch {
	ReadsCode,
	RunsTests,
	ChangesNothing,
	StaysOffline,
}

/// An agent that can be added.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listing {
	pub key: String,
	pub title: Title,
	pub face: Face,
	pub section: Section,
	pub manual: Manual,
	/// The person uses it.
	pub added: bool,
	/// The agent of the market it does the job of.
	pub instead_of: Option<String>,
	/// Who made it and which version, when it is not ours.
	pub byline: Option<String>,
	pub trial: Option<Trial>,
	/// What it is held to. Empty for one that writes, which has what the task has.
	pub touches: Vec<Touch>,
}

/// What two agents found in the same task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trial {
	pub task: String,
	pub rival: (String, Face),
	pub rows: Vec<TrialRow>,
	pub rival_seconds: u32,
	pub seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrialRow {
	pub text: String,
	pub rival: bool,
	pub found: bool,
	/// Pictures of what goes wrong: a title, a note and whether the photo is there.
	pub shots: Vec<(String, String, bool)>,
}

/// An agent file of one of the tools the person has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Found {
	pub path: PathBuf,
	pub shown: String,
	/// The folder it was found in, as it is shown.
	pub folder: String,
	pub tool: Agent,
	/// The project whose folder it is in, with its name and how it looks.
	pub project: Option<(ProjectId, String, Look)>,
	pub machine: Machine,
	pub name: String,
	pub summary: String,
	pub manual: Manual,
	pub modified: Option<SystemTime>,
	pub in_use: bool,
	pub face: Face,
	/// The whole file, as it was when it was read.
	pub(crate) original: Arc<str>,
}

/// A coding agent installed here, which may have agents of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Installed {
	pub tool: Agent,
	/// Where it keeps them, as it is shown.
	pub folder: String,
	/// The person said its agents may be read.
	pub allowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingStatus {
	Fixed,
	Asks,
}

/// Something an agent saw in a task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
	pub face: Face,
	pub text: String,
	pub project: Look,
	pub task: String,
	pub status: FindingStatus,
	pub at: SystemTime,
}

/// Why an agent of the market would help one of the person's projects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spotlight {
	pub project: String,
	pub look: Look,
	pub headline: String,
	pub body: String,
	pub listing: String,
}

/// All there is about agents for one job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Agents {
	/// Where the tools keep their things. `None` without a database, which reads nothing.
	pub(crate) home: Option<PathBuf>,
	/// Which reading of the folders is the last one asked for.
	pub(crate) pass: u64,
	/// False until the engine has read what there is.
	pub ready: bool,
	pub mine: Vec<Arc<Specialist>>,
	pub market: Vec<Arc<Listing>>,
	pub found: Vec<Arc<Found>>,
	pub installed: Vec<Installed>,
	/// Files that look like agents and could not be read.
	pub skipped: usize,
	/// The folders are being read.
	pub looking: bool,
	pub findings: Vec<Finding>,
	pub spotlight: Option<Spotlight>,
	/// Ayudante can make an agent the person describes.
	pub helper_makes: bool,
}
