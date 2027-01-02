//! The computer Astreo is in: the accounts of the person, the programs, how busy it is and the room
//! that the copies of the tasks take.
//!
//! Nothing here looks by itself: the window asks when it comes to the front or opens the page.
//! Without a store, as in a test, it is never asked, so the sample shows what is drawn.

mod accounts;
mod apart;
mod awake;
mod copies;
mod load;
mod run;
mod startup;

use std::{
	path::{Path, PathBuf},
	sync::Arc,
	time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::{Agent, Update, engine::State};

pub(crate) use accounts::SigningIn;
pub(crate) use apart::{Apart, leave_no_memory, leave_open_files, prepare_to_fork};
pub(crate) use awake::Awake;
pub(crate) use load::Meter;
pub(crate) use run::{run, run_until_stopped, watched};
pub use startup::{BY_ITSELF, WITHOUT_WINDOW, set_up_service};

/// What is known of this computer. What is not known yet is not there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Computer {
	/// Of Astreo.
	pub version: String,
	/// Who is signed in.
	pub accounts: Vec<Account>,
	/// What the person can sign in to.
	pub others: Vec<Other>,
	/// A sign-in that the person has not finished in the browser.
	pub signing_in: Option<Signing>,
	pub programs: Vec<Program>,
	/// What can be given work.
	pub models: Vec<ModelChoice>,
	pub load: Option<Load>,
	pub copies: Option<Copies>,
	/// Whether Astreo opens with the computer. There is none when it can't, such as when it is not
	/// installed.
	pub starts: Option<bool>,
	/// Whether Astreo brings its newer versions there, by itself or when asked.
	#[serde(default)]
	pub updates_itself: bool,
	/// The other machines of the person.
	pub devices: Vec<Device>,
}

/// Where the person has an account. Each has a program, and only that one sees the password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Service {
	Claude,
	Codex,
	GitHub,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
	pub service: Service,
	/// What the person pays, in the words of the service: «max», «pro».
	pub plan: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Other {
	pub service: Service,
	/// Without its program there is nothing to sign in with.
	pub installed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signing {
	pub service: Service,
	/// What the person has to write in the browser, for a service that asks for it.
	pub code: Option<String>,
}

/// An agent that is in this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
	pub agent: Agent,
	pub version: Option<String>,
	pub trouble: Option<ProgramTrouble>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgramTrouble {
	TooOld {
		needed: String,
	},
	/// It is there and does not answer.
	Broken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
	pub agent: Agent,
	/// What [`crate::Role::model`] keeps.
	pub id: Option<String>,
	pub name: String,
}

/// How busy the computer is. Memory and disk are in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Load {
	/// From 0 to 1, of all its processors.
	pub processor: f32,
	pub memory: Share,
	/// Of the disk where the copies are.
	pub disk: Share,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
	pub used: u64,
	pub total: u64,
}

impl Share {
	pub fn part(self) -> f32 {
		if self.total == 0 {
			0.
		} else {
			(self.used as f64 / self.total as f64) as f32
		}
	}
}

/// What the copies of the projects take, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copies {
	pub open: u64,
	/// Of tasks that are not in the list any more.
	pub closed: u64,
	pub deleting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub i64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
	pub id: DeviceId,
	pub kind: DeviceKind,
	pub name: String,
	/// There is none while it is connected.
	pub last_seen: Option<SystemTime>,
	pub since: SystemTime,
	/// The agents the person already had in it.
	pub agents: Vec<Agent>,
	/// How many of theirs there are.
	pub agent_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
	Computer,
	Phone,
}

/// Something of this computer that was asked for and did not work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComputerFailure {
	/// The person did not finish, or the service said no.
	SignIn(Service),
	SignOut(Service),
	/// Some copies have work that is nowhere else, so they stay.
	CopiesKept {
		count: usize,
	},
	Startup {
		detail: String,
	},
}

/// Coming back to the window many times in a row does not start programs each time.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// What only the engine needs to know of the computer.
#[derive(Default)]
pub(crate) struct Looks {
	looked_at: Option<Instant>,
	pub(crate) signing_in: Option<SigningIn>,
	pub(crate) meter: Option<Meter>,
	pub(crate) awake: Awake,
}

impl State {
	/// Finds out again who is signed in and what is installed.
	pub(crate) fn look_at_computer(&mut self) {
		let recent = self
			.looks
			.looked_at
			.is_some_and(|at| at.elapsed() < LOOK_AGAIN);
		if !recent {
			self.look_again();
		}
	}

	pub(crate) fn look_again(&mut self) {
		let Some(data) = self.data_folder() else {
			return;
		};
		self.looks.looked_at = Some(Instant::now());
		self.work(
			"computer",
			move || look(&data),
			|state, found| {
				state.change_computer(|computer| {
					computer.version = env!("CARGO_PKG_VERSION").into();
					computer.accounts = found.accounts;
					computer.others = found.others;
					computer.programs = found.programs;
					computer.models = found.models;
					computer.starts = found.starts;
				});
			},
		);
	}

	/// Where Astreo keeps what is its own, next to the database.
	pub(crate) fn data_folder(&self) -> Option<PathBuf> {
		Some(self.store.as_ref()?.folder().to_owned())
	}

	/// Changes what is known and tells it, if it is not the same.
	pub(crate) fn change_computer(&mut self, change: impl FnOnce(&mut Computer)) {
		let mut computer = (*self.data.computer).clone();
		change(&mut computer);
		if *self.data.computer != computer {
			self.data.computer = Arc::new(computer);
			self.tell_computer();
		}
	}

	pub(crate) fn tell_computer(&self) {
		self.tell(Update::Computer(self.data.computer.clone()));
	}
}

/// How the person knows this computer.
pub(crate) fn name() -> String {
	let name = sysinfo::System::host_name().unwrap_or_default();
	// What the system adds for the network says nothing to them.
	let name = name.strip_suffix(".local").unwrap_or(&name);
	name.to_owned()
}

struct Found {
	accounts: Vec<Account>,
	others: Vec<Other>,
	programs: Vec<Program>,
	models: Vec<ModelChoice>,
	starts: Option<bool>,
}

fn look(data: &Path) -> Found {
	let (accounts, others, programs) = accounts::look(data);
	Found {
		models: models(&programs),
		accounts,
		others,
		programs,
		starts: startup::is_on(),
	}
}

/// The names Claude Code always knows, for the newest of each size. Codex works with the one of its
/// own settings.
fn models(programs: &[Program]) -> Vec<ModelChoice> {
	let works = |agent| {
		programs
			.iter()
			.any(|program| program.agent == agent && program.trouble.is_none())
	};
	let choice = |agent, id: Option<&str>, name: &str| ModelChoice {
		agent,
		id: id.map(str::to_owned),
		name: name.into(),
	};
	let mut models = Vec::new();
	if works(Agent::Claude) {
		models.extend([
			choice(Agent::Claude, Some("opus"), "Opus"),
			choice(Agent::Claude, Some("sonnet"), "Sonnet"),
			choice(Agent::Claude, Some("haiku"), "Haiku"),
		]);
	}
	if works(Agent::Codex) {
		models.push(choice(Agent::Codex, None, "Codex"));
	}
	models
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_what_works_can_be_given_work() {
		let program = |agent, trouble| Program {
			agent,
			version: Some("1.0".into()),
			trouble,
		};
		let names = |programs: &[Program]| {
			let models = models(programs);
			models
				.into_iter()
				.map(|model| model.name)
				.collect::<Vec<_>>()
		};
		assert!(names(&[]).is_empty());
		assert_eq!(names(&[program(Agent::Codex, None)]), ["Codex"]);
		let broken = program(Agent::Codex, Some(ProgramTrouble::Broken));
		assert_eq!(
			names(&[program(Agent::Claude, None), broken]),
			["Opus", "Sonnet", "Haiku"]
		);
	}
}
