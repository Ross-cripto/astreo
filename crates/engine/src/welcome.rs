//! The first time: which agents this computer has, signing in to them and the specialists the
//! person had already made for them.

use std::{
	collections::HashMap,
	env, fs,
	io::Read,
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
	agent::{FindError, SignIn, find, sign_in},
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
	Tour,
	Done,
}

/// Who can write the code, as this computer has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
	pub agent: Agent,
	pub state: WriterState,
	pub own_agents: OwnAgents,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriterState {
	Missing,
	TooOld {
		found: String,
		needed: &'static str,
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

/// The specialists the person made for an agent, in its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnAgents {
	/// There are none.
	None,
	/// There is a folder with some, and the person has not said that it may be read.
	Unread,
	Read(usize),
}

#[derive(Default)]
pub(crate) struct Writers {
	list: Vec<Writer>,
	programs: HashMap<Agent, PathBuf>,
	/// What ends the wait of each sign-in that is going on.
	signing_in: HashMap<Agent, Arc<AtomicBool>>,
	looking: bool,
}

const WRITERS: [Agent; 2] = [Agent::Claude, Agent::Codex];

impl State {
	/// Looks for the agents and tells what there is.
	pub(crate) fn find_writers(&mut self) {
		if std::mem::replace(&mut self.writers.looking, true) {
			return;
		}
		let readable = self.settings.own_agents.clone();
		self.work(
			"find agents",
			move || {
				let readable = &readable;
				thread::scope(|scope| {
					WRITERS
						.map(|agent| scope.spawn(move || look(agent, readable)))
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
		);
	}

	/// Opens the agent's own page to sign in. Only the person asks for it.
	pub(crate) fn sign_in(&mut self, agent: Agent) {
		let Some(program) = self.writers.programs.get(&agent).cloned() else {
			return;
		};
		if self.writers.signing_in.contains_key(&agent) {
			return;
		}
		let stop = Arc::new(AtomicBool::new(false));
		self.writers.signing_in.insert(agent, stop.clone());
		self.set_writer(agent, WriterState::SigningIn);
		let readable = self.settings.own_agents.clone();
		self.work(
			"sign in",
			move || {
				_ = sign_in(agent, &program, &stop);
				(look(agent, &readable), stop)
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
				state.put_writer(writer, program);
				state.tell_writers();
			},
		);
	}

	pub(crate) fn stop_signing_in(&mut self, agent: Agent) {
		if let Some(stop) = self.writers.signing_in.remove(&agent) {
			stop.store(true, Ordering::Relaxed);
			self.set_writer(agent, WriterState::SignedOut { tried: false });
		}
	}

	/// Reads the specialists the person made for these agents, and for no others. What they said is
	/// kept in the settings.
	pub(crate) fn read_own_agents(&mut self, readable: Vec<Agent>) {
		let mut settings = self.settings.clone();
		settings.own_agents.clone_from(&readable);
		self.set_settings(settings);
		let Some(home) = env::home_dir() else {
			return;
		};
		self.work(
			"read agents",
			move || WRITERS.map(|agent| own_agents(&home, agent, &readable)),
			|state, found| {
				for (agent, own_agents) in WRITERS.into_iter().zip(found) {
					for writer in &mut state.writers.list {
						if writer.agent == agent {
							writer.own_agents = own_agents;
						}
					}
				}
				state.tell_writers();
			},
		);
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
		for writer in &mut self.writers.list {
			if writer.agent == agent {
				writer.state = state.clone();
			}
		}
		self.tell_writers();
	}

	fn tell_writers(&self) {
		self.tell(Update::Writers(Arc::new(self.writers.list.clone())));
	}
}

fn look(agent: Agent, readable: &[Agent]) -> (Writer, Option<PathBuf>) {
	let (state, program) = match find(agent) {
		Ok(found) => {
			let state = match found.sign_in {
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
	let own_agents = match env::home_dir() {
		Some(home) => own_agents(&home, agent, readable),
		None => OwnAgents::None,
	};
	let writer = Writer {
		agent,
		state,
		own_agents,
	};
	(writer, program)
}

/// What bounds a look at a folder that can have anything in it.
const MOST_FILES: usize = 2000;
const DEEPEST: usize = 4;
/// The name of an agent is at the beginning of its file.
const BEGINNING: u64 = 64 * 1024;

fn own_agents(home: &Path, agent: Agent, readable: &[Agent]) -> OwnAgents {
	let (folder, extension) = match agent {
		Agent::Claude => (".claude/agents", "md"),
		Agent::Codex => (".codex/agents", "toml"),
		Agent::Cursor => return OwnAgents::None,
	};
	let mut files = Vec::new();
	collect(&home.join(folder), extension, 0, &mut files);
	if files.is_empty() {
		OwnAgents::None
	} else if readable.contains(&agent) {
		OwnAgents::Read(files.iter().filter(|file| has_name(file, agent)).count())
	} else {
		OwnAgents::Unread
	}
}

fn collect(folder: &Path, extension: &str, depth: usize, files: &mut Vec<PathBuf>) {
	let Ok(entries) = fs::read_dir(folder) else {
		return;
	};
	for entry in entries.flatten() {
		if files.len() >= MOST_FILES {
			return;
		}
		let path = entry.path();
		// A link is passed over: it may lead out of the folder the person said yes to.
		let Ok(kind) = entry.file_type() else {
			continue;
		};
		if kind.is_dir() && depth < DEEPEST {
			collect(&path, extension, depth + 1, files);
		} else if kind.is_file() && path.extension().is_some_and(|found| found == extension) {
			files.push(path);
		}
	}
}

/// Without a name it is a document that lives beside the agents.
fn has_name(file: &Path, agent: Agent) -> bool {
	let mut beginning = Vec::new();
	let read = fs::File::open(file)
		.and_then(|file| file.take(BEGINNING).read_to_end(&mut beginning))
		.is_ok();
	let text = String::from_utf8_lossy(&beginning);
	let mut lines = text.lines();
	read && match agent {
		Agent::Codex => lines.take_while(|line| !line.starts_with('[')).any(|line| {
			line.split_once('=')
				.is_some_and(|(key, _)| key.trim() == "name")
		}),
		_ => {
			lines.next().is_some_and(|line| line.trim_end() == "---")
				&& lines
					.take_while(|line| line.trim_end() != "---")
					.any(|line| {
						line.strip_prefix("name:")
							.is_some_and(|name| !name.trim().is_empty())
					})
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn own_agents_are_counted_only_with_permission() {
		let home = tempfile::tempdir().unwrap();
		let write = |path: &str, text: &str| {
			let path = home.path().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, text).unwrap();
		};
		let count = |agent, readable: &[Agent]| own_agents(home.path(), agent, readable);
		assert_eq!(count(Agent::Claude, &[Agent::Claude]), OwnAgents::None);

		write(
			".claude/agents/reviewer.md",
			"---\nname: reviewer\n---\nReview.",
		);
		write(".claude/agents/team/tests.md", "---\nname: tests\n---\n");
		write(".claude/agents/README.md", "# How these work\nname: none\n");
		write(".codex/agents/security.toml", "name = \"security\"\n");
		write(".codex/agents/notes.toml", "[other]\nname = \"no\"\n");
		assert_eq!(count(Agent::Claude, &[]), OwnAgents::Unread);
		assert_eq!(count(Agent::Claude, &[Agent::Codex]), OwnAgents::Unread);
		assert_eq!(count(Agent::Claude, &[Agent::Claude]), OwnAgents::Read(2));
		assert_eq!(count(Agent::Codex, &[Agent::Codex]), OwnAgents::Read(1));
	}

	#[test]
	fn a_link_out_of_the_folder_is_not_followed() {
		let home = tempfile::tempdir().unwrap();
		let agents = home.path().join(".claude/agents");
		fs::create_dir_all(&agents).unwrap();
		let secret = home.path().join("secret.md");
		fs::write(&secret, "---\nname: secret\n---\n").unwrap();
		std::os::unix::fs::symlink(&secret, agents.join("link.md")).unwrap();
		assert_eq!(
			own_agents(home.path(), Agent::Claude, &[Agent::Claude]),
			OwnAgents::None
		);
	}
}
