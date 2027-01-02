//! What the person can get to from the keyboard: what there is to look for, and what they bring into
//! a message.
//!
//! A message keeps what was brought as what it is ([`Written`]). Only when it goes to an agent it
//! becomes text, with what each thing holds at that moment ([`hand`]).

mod copies;
mod files;
mod hand;
mod lately;
mod written;

use std::{collections::HashMap, path::PathBuf, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

pub(crate) use copies::{BIGGEST, bring as keep, read_whole};
pub use copies::{CopyFailure, Dropped};
pub use files::{ProjectFile, is_text};
pub(crate) use hand::of_task;
pub use hand::{Found, Handed, MOST_OF_ALL, MOST_OF_ONE, Source, hand, is_address};
pub use lately::Lately;
pub use written::{Brought, Part, Who, Written};

pub use crate::syntax::{NameKind, Named};

use crate::{
	CodeText, ProjectId, SpecialistId, Task, TaskId, Update,
	engine::State,
	project::{Content, read_file},
	syntax,
	terminal::Terminal,
};

/// Where a message is being written, which says what files are beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Beside {
	Task(TaskId),
	/// A task that has not started.
	Project(ProjectId),
	/// What is said to a bot.
	Nothing,
}

/// What the window asks of this part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reach {
	/// Tell all there is to look for. The files of `first` arrive before those of other projects.
	Everything { first: Option<ProjectId> },
	/// Tell what a message of a task can bring.
	FromTask(TaskId),
	/// Tell the lines of a file, to choose some.
	Lines { beside: Beside, path: String },
	/// Keep what was pasted or dropped on a message. `ticket` comes back with the answer.
	Copy {
		beside: Beside,
		ticket: u64,
		what: Dropped,
	},
	/// The person just used something. What it is called is up to the window.
	Used(String),
}

/// What this part tells.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reached {
	Lately(Arc<Lately>),
	/// The closed tasks of every project, the last closed first.
	Closed(Arc<[Arc<Task>]>),
	/// The files of a project, or those a task has in its own copy of it.
	Files(Beside, Arc<[ProjectFile]>),
	AtHand(TaskId, Arc<AtHand>),
	/// There are none when the file is not text or it is gone.
	Lines {
		beside: Beside,
		path: String,
		lines: Option<Arc<[CodeText]>>,
	},
	/// There is nothing when it could not be kept, and the failure is told apart.
	Copied {
		ticket: u64,
		brought: Option<Brought>,
	},
}

/// What a message of a task can bring, besides what is in its project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtHand {
	/// What the files it changed have.
	pub names: Vec<Named>,
	/// There is a preview to take a picture of.
	pub preview: bool,
	/// Something came out in its terminal.
	pub terminal: bool,
}

/// What this part keeps in the engine's thread.
#[derive(Default)]
pub(crate) struct Kept {
	lately: Option<Lately>,
	/// Somebody is already reading every project.
	reading: bool,
}

/// Changed files past these say nothing of their functions.
const MOST_READ_FOR_NAMES: usize = 200;

/// How much of a terminal is brought.
const LINES_OF_TERMINAL: usize = 400;

impl State {
	pub(crate) fn reach(&mut self, asked: Reach) {
		match asked {
			Reach::Everything { first } => {
				self.load_lately();
				self.tell_reached(Reached::Lately(Arc::new(
					self.reach.lately.clone().unwrap_or_default(),
				)));
				self.tell_closed();
				for (beside, files) in &self.data.files {
					self.tell_reached(Reached::Files(*beside, files.clone()));
				}
				self.read_every_project(first);
			}
			Reach::FromTask(task) => {
				self.tell_closed();
				if let Some(at_hand) = self.data.at_hand.get(&task) {
					self.tell_reached(Reached::AtHand(task, at_hand.clone()));
				}
				self.gather(task);
			}
			Reach::Lines { beside, path } => {
				let Some(folder) = self.folder_beside(beside) else {
					return;
				};
				self.work(
					"read lines",
					move || {
						let lines = match read_file(&folder, None, &path) {
							Ok(Content::Text { text, .. }) => {
								Some(syntax::color(&path, &text).into())
							}
							_ => None,
						};
						Reached::Lines {
							beside,
							path,
							lines,
						}
					},
					|state, lines| state.tell_reached(lines),
				);
			}
			Reach::Copy {
				beside,
				ticket,
				what,
			} => {
				let project = self.folder_beside(beside);
				let copies = self.copies();
				self.work(
					"keep a copy",
					move || copies::bring(&what, project.as_deref(), &copies),
					move |state, kept| {
						let brought = match kept {
							Ok(brought) => Some(brought),
							Err(failure) => {
								state.tell(Update::Failed(failure.into()));
								None
							}
						};
						state.tell_reached(Reached::Copied { ticket, brought });
					},
				);
			}
			Reach::Used(thing) => {
				self.load_lately();
				let now = SystemTime::now();
				if let Some(store) = &self.store
					&& let Err(error) = lately::write(store.db(), &thing, now)
				{
					self.tell(Update::Failed(error.into()));
				}
				let lately = self.reach.lately.get_or_insert_default();
				lately.insert(thing, now);
				let lately = Arc::new(lately.clone());
				self.tell_reached(Reached::Lately(lately));
			}
		}
	}

	fn tell_reached(&self, reached: Reached) {
		self.tell(Update::Reached(reached));
	}

	fn load_lately(&mut self) {
		if self.reach.lately.is_some() {
			return;
		}
		self.reach.lately = Some(match &self.store {
			Some(store) => lately::read(store.db()).unwrap_or_else(|error| {
				self.tell(Update::Failed(error.into()));
				Lately::new()
			}),
			None => Lately::new(),
		});
	}

	fn tell_closed(&self) {
		self.tell_reached(Reached::Closed(
			self.data
				.board
				.closed
				.iter()
				.map(|closed| closed.task.clone())
				.collect(),
		));
	}

	fn read_every_project(&mut self, first: Option<ProjectId>) {
		if std::mem::replace(&mut self.reach.reading, true) {
			return;
		}
		let projects = &self.data.world.projects;
		let mut folders: Vec<(ProjectId, PathBuf)> = projects
			.iter()
			.map(|project| (project.id, project.path.clone()))
			.collect();
		folders.sort_by_key(|(id, _)| Some(*id) != first);
		let back = self.back();
		self.work_or(
			"list files",
			move || {
				for (project, folder) in folders {
					let Some(files) = files::list(&folder) else {
						continue;
					};
					let beside = Beside::Project(project);
					if !back.apply(move |state| state.found_files(beside, files)) {
						return;
					}
				}
			},
			|state, ()| state.reach.reading = false,
			|state| state.reach.reading = false,
		);
	}

	fn found_files(&mut self, beside: Beside, files: Vec<ProjectFile>) {
		let known = self.data.files.get(&beside);
		let is_there = match beside {
			Beside::Project(project) => self.data.world.project(project).is_some(),
			Beside::Task(task) => self.data.world.task(task).is_some(),
			Beside::Nothing => false,
		};
		if !is_there || known.is_some_and(|known| **known == *files) {
			return;
		}
		let files: Arc<[ProjectFile]> = files.into();
		self.data.files.insert(beside, files.clone());
		self.tell_reached(Reached::Files(beside, files));
	}

	fn gather(&mut self, task: TaskId) {
		let Some(project) = self.data.world.task(task).map(|task| task.project) else {
			return;
		};
		// The files of its copy are its own; without one, they are those of the project.
		let (beside, folder) = match self.folder_of_copy(task) {
			Some(copy) => (Beside::Task(task), copy),
			None => match self.folder_beside(Beside::Project(project)) {
				Some(folder) => (Beside::Project(project), folder),
				None => return,
			},
		};
		let changed: Vec<String> = self
			.data
			.changes
			.get(&task)
			.iter()
			.flat_map(|changes| &changes.files)
			.take(MOST_READ_FOR_NAMES)
			.map(|file| file.path.clone())
			.collect();
		let terminals = self.terminals_of(task);
		let preview = self.page_of(task).is_some();
		let back = self.back();
		self.work(
			"gather",
			move || {
				let files = files::list(&folder)?;
				back.apply(move |state| state.found_files(beside, files));
				let names = |path| match read_file(&folder, None, path) {
					Ok(Content::Text { text, .. }) => syntax::names(path, &text),
					_ => Vec::new(),
				};
				Some(AtHand {
					names: changed.iter().flat_map(|path| names(path)).collect(),
					preview,
					terminal: last_said(&terminals).is_some(),
				})
			},
			move |state, at_hand| {
				// Without its folder, what was known is the best there is.
				let Some(at_hand) = at_hand.map(Arc::new) else {
					return;
				};
				state.data.at_hand.insert(task, at_hand.clone());
				state.tell_reached(Reached::AtHand(task, at_hand));
			},
		);
	}

	fn folder_beside(&mut self, beside: Beside) -> Option<PathBuf> {
		match beside {
			Beside::Task(task) => self.folder_of(task),
			Beside::Project(project) => Some(self.data.world.project(project)?.path.clone()),
			Beside::Nothing => None,
		}
	}

	/// Where the files of a task are: in its copy, or in its project while it has none.
	fn folder_of(&mut self, task: TaskId) -> Option<PathBuf> {
		if let Some(copy) = self.folder_of_copy(task) {
			return Some(copy);
		}
		let world = &self.data.world;
		let project = world.project(world.task(task)?.project)?;
		Some(project.path.clone())
	}

	/// Where what is pasted is kept: next to the database.
	pub(crate) fn copies(&self) -> PathBuf {
		self.store
			.as_ref()
			.and_then(|store| {
				PathBuf::from(store.db().path()?)
					.parent()
					.map(PathBuf::from)
			})
			.unwrap_or_else(|| std::env::temp_dir().join("astreo"))
			.join("brought")
	}

	/// What there is to say of the tasks and the agents that a message brings.
	fn told_of(
		&mut self,
		written: &Written,
	) -> (HashMap<TaskId, String>, HashMap<SpecialistId, String>) {
		let (mut tasks, mut agents) = (HashMap::new(), HashMap::new());
		for part in written.parts() {
			match part {
				Part::Brought(Brought::Task { id, .. }) => {
					self.load_conversation(*id);
					let mut closed = self.data.board.closed.iter().map(|closed| &closed.task);
					let closed = || closed.find(|task| task.id == *id);
					if let Some(other) = self.data.world.task(*id).or_else(closed) {
						let conversation = self.data.conversations.get(id).map(|it| &**it);
						tasks.insert(*id, hand::of_task(other, conversation));
					}
				}
				Part::Brought(Brought::Bot {
					who: Who::Agent(id),
					..
				}) => {
					self.know_agents();
					let known = self.data.agents.mine.iter().find(|agent| agent.id == *id);
					if let Some(agent) = known {
						agents.insert(*id, hand::of_agent(&agent.manual));
					}
				}
				_ => {}
			}
		}
		(tasks, agents)
	}

	/// Where what is brought into a message for a bot is. Its files are those of `beside`.
	pub(crate) fn source_for_bot(&mut self, beside: Beside, written: &Written) -> Source {
		let (tasks, agents) = self.told_of(written);
		Source {
			folder: self.folder_beside(beside).unwrap_or_default(),
			copies: self.copies(),
			tasks,
			agents,
			..Source::default()
		}
	}

	/// Where what a message of a task brings is, for the thread that hands it to the agent.
	pub(crate) fn source_of(&mut self, task: TaskId, written: &Written) -> Source {
		let (tasks, mut agents) = self.told_of(written);
		for agent in &self.data.agents.mine {
			// It comes by itself, to look at what this one does.
			if let Some(told) = agents.get_mut(&agent.id)
				&& agent.manual.only_looks()
			{
				*told = hand::of_looker().into();
			}
		}
		let brings_terminal = written
			.parts()
			.iter()
			.any(|part| matches!(part, Part::Brought(Brought::Terminal)));
		Source {
			folder: self.folder_of(task).unwrap_or_default(),
			copies: self.copies(),
			changes: self.data.changes.get(&task).cloned(),
			tasks,
			agents,
			preview: self.page_of(task),
			terminal: brings_terminal
				.then(|| last_said(&self.terminals_of(task)))
				.flatten(),
		}
	}
}

/// The last that came out of the terminal that said something last.
fn last_said(terminals: &[Arc<Terminal>]) -> Option<String> {
	terminals
		.iter()
		.filter_map(|terminal| terminal.last_text(LINES_OF_TERMINAL))
		.max_by_key(|(at, _)| *at)
		.map(|(_, text)| text)
}

#[cfg(test)]
mod tests;
