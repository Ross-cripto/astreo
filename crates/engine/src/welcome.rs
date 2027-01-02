//! The first time: which agents this computer has, signing in to them and the specialists the
//! person had already made for them.

use std::{
	collections::HashMap,
	env, fs,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	thread,
};

use serde::{Deserialize, Serialize};

use crate::{
	Agent, Update,
	agent::{Account, FindError, SignIn, find},
	engine::State,
};

/// How far the person got the first time. The app goes on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Welcome {
	#[default]
	Intro,
	/// Who writes the code.
	Writers,
	/// Whether to bring the agents the person already had.
	OwnAgents,
	/// From which other computers it is used.
	Devices,
	Tour,
	Done,
}

/// Who can write the code, as this computer has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writer {
	pub agent: Agent,
	pub state: WriterState,
	/// The person made specialists for it, which are not read until they say so.
	pub has_specialists: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterState {
	Missing,
	TooOld {
		found: String,
		needed: String,
	},
	/// It is there and does not answer.
	Broken,
	/// `tried` once the person asked to sign in and it did not end well.
	SignedOut {
		tried: bool,
	},
	/// Its page is open in the browser.
	SigningIn,
	/// With the plan it says the person has, in its own words ("max", "pro").
	Ready {
		plan: Option<String>,
	},
}

#[derive(Default)]
pub(crate) struct Writers {
	pub(crate) list: Vec<Writer>,
	programs: HashMap<Agent, PathBuf>,
	/// What ends the wait of each sign-in that is going on.
	signing_in: HashMap<Agent, Arc<AtomicBool>>,
	looking: bool,
}

const WRITERS: [Agent; 2] = [Agent::Claude, Agent::Codex];

impl State {
	/// How an agent was the last time it was looked at, if it was.
	pub(crate) fn writer(&self, agent: Agent) -> Option<&WriterState> {
		let known = self.writers.list.iter().find(|known| known.agent == agent);
		known.map(|known| &known.state)
	}

	/// Looks for the agents and tells what there is.
	pub(crate) fn find_writers(&mut self) {
		let Some(accounts) = self.accounts() else {
			return;
		};
		if std::mem::replace(&mut self.writers.looking, true) {
			return;
		}
		self.work_or(
			"find agents",
			move || {
				thread::scope(|scope| {
					accounts
						.each_ref()
						.map(|account| scope.spawn(move || look(account)))
						.map(|looking| looking.join().ok())
				})
			},
			|state, found| {
				state.writers.looking = false;
				for (writer, program) in found.into_iter().flatten() {
					state.put_writer(writer, program);
				}
				state.tell_writers();
			},
			|state| state.writers.looking = false,
		);
	}

	/// Opens the agent's own page to sign in. Only the person asks for it.
	pub(crate) fn sign_in(&mut self, agent: Agent) {
		let accounts = self.accounts().into_iter().flatten();
		let Some(account) = accounts.into_iter().find(|account| account.agent == agent) else {
			return;
		};
		if self.writers.signing_in.contains_key(&agent) {
			return;
		}
		let stop = Arc::new(AtomicBool::new(false));
		self.writers.signing_in.insert(agent, stop.clone());
		self.set_writer(agent, WriterState::SigningIn);
		let program = self.writers.programs.get(&agent).cloned();
		let waited = stop.clone();
		self.work_or(
			"sign in",
			move || {
				let program = program.or_else(|| Some(find(agent).ok()?.program));
				if let Some(program) = program {
					_ = account.sign_in(&program, &stop);
				}
				(look(&account), stop)
			},
			move |state, ((mut writer, program), stop)| {
				let signing_in = &mut state.writers.signing_in;
				if signing_in
					.get(&agent)
					.is_none_or(|current| !Arc::ptr_eq(current, &stop))
				{
					// The person stopped waiting, and maybe began again.
					return;
				}
				signing_in.remove(&agent);
				if let WriterState::SignedOut { tried } = &mut writer.state {
					*tried = true;
				}
				let is_in = matches!(writer.state, WriterState::Ready { .. });
				state.put_writer(writer, program);
				state.tell_writers();
				state.look_again();
				if is_in {
					state.start_signed_out(agent);
				}
			},
			move |state| {
				let signing_in = &mut state.writers.signing_in;
				if signing_in
					.get(&agent)
					.is_some_and(|current| Arc::ptr_eq(current, &waited))
				{
					signing_in.remove(&agent);
					state.set_writer(agent, WriterState::SignedOut { tried: true });
					state.tell_writers();
				}
			},
		);
	}

	/// There are none without a folder for Astreo.
	fn accounts(&self) -> Option<[Account; 2]> {
		let data = &self.places.tools.as_ref()?.data;
		Some(WRITERS.map(|agent| Account::of(agent, data)))
	}

	pub(crate) fn stop_signing_in(&mut self, agent: Agent) {
		if let Some(stop) = self.writers.signing_in.remove(&agent) {
			stop.store(true, Ordering::Relaxed);
			self.set_writer(agent, WriterState::SignedOut { tried: false });
		}
	}

	fn put_writer(&mut self, mut writer: Writer, program: Option<PathBuf>) {
		let writers = &mut self.writers;
		match program {
			Some(program) => writers.programs.insert(writer.agent, program),
			None => writers.programs.remove(&writer.agent),
		};
		if writers.signing_in.contains_key(&writer.agent)
			&& !matches!(writer.state, WriterState::Ready { .. })
		{
			writer.state = WriterState::SigningIn;
		}
		match writers
			.list
			.iter_mut()
			.find(|known| known.agent == writer.agent)
		{
			Some(known) => {
				// It said before that it did not go well, and nothing has changed since.
				if let (WriterState::SignedOut { tried: true }, WriterState::SignedOut { tried }) =
					(&known.state, &mut writer.state)
				{
					*tried = true;
				}
				*known = writer;
			}
			None => writers.list.push(writer),
		}
	}

	fn set_writer(&mut self, agent: Agent, state: WriterState) {
		let list = &mut self.writers.list;
		match list.iter_mut().find(|writer| writer.agent == agent) {
			Some(writer) => writer.state = state,
			// Nobody looked for it: the person signs in from a task.
			None => list.push(Writer {
				agent,
				state,
				has_specialists: false,
			}),
		}
		self.tell_writers();
	}

	fn tell_writers(&mut self) {
		self.tell(Update::Writers(Arc::new(self.writers.list.clone())));
		self.see_who_makes_agents();
	}

	/// Whether nothing is known that keeps an agent from thinking. One that nobody has looked at yet
	/// could be the only one there is.
	pub(crate) fn could_think(&self, agent: Agent) -> bool {
		use WriterState::{Broken, Missing, SignedOut, TooOld};
		!matches!(
			self.writer(agent),
			Some(Broken | Missing | SignedOut { .. } | TooOld { .. })
		)
	}
}

fn look(account: &Account) -> (Writer, Option<PathBuf>) {
	let agent = account.agent;
	let (state, program) = match find(agent) {
		Ok(found) => {
			let state = match account.status(&found.program) {
				SignIn::In { plan } => WriterState::Ready { plan },
				SignIn::Out => WriterState::SignedOut { tried: false },
				// Its first session will tell.
				SignIn::Unknown => WriterState::Ready { plan: None },
			};
			(state, Some(found.program))
		}
		Err(FindError::TooOld { found, needed }) => (WriterState::TooOld { found, needed }, None),
		Err(FindError::Broken { .. }) => (WriterState::Broken, None),
		Err(FindError::Missing | FindError::Unsupported) => (WriterState::Missing, None),
	};
	let writer = Writer {
		agent,
		state,
		has_specialists: env::home_dir().is_some_and(|home| has_specialists(&home, agent)),
	};
	(writer, program)
}

/// What bounds a look at a folder that can have anything in it.
const MOST_ENTRIES: usize = 2000;
const DEEPEST: usize = 4;

/// Whether the folder of an agent has files of specialists. None is read: nobody has said yes.
fn has_specialists(home: &Path, agent: Agent) -> bool {
	let (folder, extension) = match agent {
		Agent::Claude => (".claude/agents", "md"),
		Agent::Codex => (".codex/agents", "toml"),
		Agent::Cursor => return false,
	};
	has_file(&home.join(folder), extension, 0, &mut 0)
}

fn has_file(folder: &Path, extension: &str, depth: usize, seen: &mut usize) -> bool {
	let Ok(entries) = fs::read_dir(folder) else {
		return false;
	};
	for entry in entries.flatten() {
		*seen += 1;
		if *seen > MOST_ENTRIES {
			return false;
		}
		let path = entry.path();
		// A link is passed over: it may lead out of the folder.
		let found = entry.file_type().is_ok_and(|kind| {
			if kind.is_dir() {
				depth < DEEPEST && has_file(&path, extension, depth + 1, seen)
			} else {
				kind.is_file() && path.extension().is_some_and(|found| found == extension)
			}
		});
		if found {
			return true;
		}
	}
	false
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_files_of_specialists_count() {
		let home = tempfile::tempdir().unwrap();
		let write = |path: &str| {
			let path = home.path().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, "").unwrap();
		};
		let has = |agent| has_specialists(home.path(), agent);
		assert!(!has(Agent::Claude));
		write("secret.md");
		write(".claude/agents/notes.txt");
		std::os::unix::fs::symlink(
			home.path().join("secret.md"),
			home.path().join(".claude/agents/link.md"),
		)
		.unwrap();
		assert!(!has(Agent::Claude));
		write(".claude/agents/team/tests.md");
		assert!(has(Agent::Claude));
		assert!(!has(Agent::Codex));
		write(".codex/agents/security.toml");
		assert!(has(Agent::Codex));
	}
}
