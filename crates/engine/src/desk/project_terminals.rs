//! The terminals of a project, for when no task is in sight: the person's shell in the folder of the
//! project, behind a wall of its own.
//!
//! They go by the same commands and news as those of a task, under an id that no task has, so that
//! they get to a device of this computer like any other.
//!
//! Only in projects of the person. The folder of a project of others is where the copies of its tasks
//! come from, and nothing of its code runs there.

use std::{collections::HashMap, ffi::OsString, path::PathBuf, sync::Arc};

use super::{
	Barrier, Halt,
	apart::Walls,
	bring::{self, private_folder},
	shell,
	terminals::{self, Held},
};
use crate::{
	Origin, ProjectId, TaskId, Update, agent,
	engine::PANICKED,
	engine::State,
	sandbox::WallError,
	sandbox::{Enclosure, Wall},
	terminal::{Session, SessionId, Stage, TerminalCommand},
};

impl TaskId {
	/// Where the terminals of a project are. The ids of tasks are never negative.
	pub fn terminals_of(project: ProjectId) -> Self {
		Self(-project.0)
	}

	/// The project it stands for, when it is not a task.
	pub fn terminals_project(self) -> Option<ProjectId> {
		(self.0 < 0).then(|| ProjectId(-self.0))
	}
}

/// What there is while a project has a terminal. The wall falls with the last one.
#[derive(Default)]
pub(super) struct ProjectPlace {
	wall: Barrier,
	/// Which place this is: what an older one finds out is for nobody.
	rise: u64,
	pub(super) terminals: Vec<Held>,
}

impl ProjectPlace {
	/// Gives what ends all of it.
	fn end(self) -> impl FnOnce() + Send + 'static {
		let stages: Vec<_> = (self.terminals.into_iter())
			.map(|held| held.shown.stage)
			.collect();
		let wall = self.wall;
		move || {
			terminals::end(stages);
			if let Barrier::Up(walls) = wall {
				walls.fall();
			}
		}
	}
}

/// Where the shell of a project starts and what it has at hand.
struct Room {
	folder: PathBuf,
	private: PathBuf,
	shells: PathBuf,
	/// For macOS, where Astreo keeps what its developer tools found.
	#[cfg_attr(not(target_os = "macos"), expect(dead_code))]
	data: PathBuf,
}

/// No agent, no account and no key: the folder of the project and where libraries come from.
fn raise(room: &Room) -> Result<Enclosure, Halt> {
	let failed = |error: std::io::Error| Halt::Wall(error.into());
	private_folder(&room.private).map_err(failed)?;
	shell::write(&room.shells).map_err(failed)?;
	#[cfg(target_os = "macos")]
	bring::give_tools_from(&room.data, &room.private);
	let mut wall = Wall::new(&room.folder, &room.private);
	wall.readable = vec![room.shells.clone()];
	wall.path = agent::person_path();
	wall.hosts = bring::libraries();
	wall.environment = bring::signs_as(&room.folder);
	Enclosure::raise(wall).map_err(Halt::Wall)
}

impl State {
	pub(super) fn project_terminal_command(
		&mut self,
		project: ProjectId,
		command: TerminalCommand,
	) {
		match command {
			TerminalCommand::Open => self.open_project_terminal(project),
			TerminalCommand::Rename(id, name) => {
				self.change_project_terminal(project, id, |held| {
					let name = name.trim();
					held.shown.name = (!name.is_empty()).then(|| name.into());
				})
			}
			TerminalCommand::Close(id) => self.close_project_terminal(project, id),
			TerminalCommand::Again(id) => {
				let mut old = None;
				self.change_project_terminal(project, id, |held| {
					if !matches!(held.shown.stage, Stage::Opening) {
						old = Some(std::mem::replace(&mut held.shown.stage, Stage::Opening));
					}
				});
				if let Some(old) = old {
					self.places.end(move || terminals::end(vec![old]));
					self.raise_project_wall(project);
					self.run_project_terminal(project, id);
				}
			}
		}
	}

	fn open_project_terminal(&mut self, project: ProjectId) {
		let known = self.data.world.project(project);
		let takes = known.is_some_and(|known| known.origin == Origin::Own && !known.missing);
		if self.places.tools.is_none() || !takes {
			return;
		}
		let id = SessionId(self.places.sessions + 1);
		self.places.sessions = id.0;
		let place = self.places.projects.entry(project).or_default();
		let number = (1..)
			.find(|number| {
				let mut others = place.terminals.iter();
				!others.any(|held| held.shown.number == *number)
			})
			.unwrap_or_default();
		place.terminals.push(Held {
			shown: Session {
				id,
				name: None,
				number,
				stage: Stage::Opening,
			},
			line: Arc::<[OsString]>::from(Vec::new()),
		});
		self.tell_project_terminals(project);
		self.raise_project_wall(project);
		self.run_project_terminal(project, id);
	}

	fn raise_project_wall(&mut self, project: ProjectId) {
		let (Some(tools), Some(known)) = (&self.places.tools, self.data.world.project(project))
		else {
			return;
		};
		let data = tools.data.clone();
		let room = Room {
			folder: known.path.clone(),
			private: data.join("terminals").join(project.0.to_string()),
			shells: data.join("shells"),
			data,
		};
		let rise = self.places.turns + 1;
		let Some(place) = self.places.projects.get_mut(&project) else {
			return;
		};
		if !matches!(place.wall, Barrier::Down) {
			return;
		}
		place.wall = Barrier::Rising;
		place.rise = rise;
		self.places.turns = rise;
		self.work_or(
			"wall",
			move || raise(&room).map(Walls::one),
			move |state, raised| state.project_wall_raised(project, rise, raised),
			move |state| {
				let halt = Halt::Wall(WallError::Rejected(PANICKED.into()));
				state.project_wall_raised(project, rise, Err(halt));
			},
		);
	}

	fn project_wall_raised(&mut self, project: ProjectId, rise: u64, raised: Result<Walls, Halt>) {
		let place = self.places.projects.get_mut(&project);
		let Some(place) = place.filter(|place| place.rise == rise) else {
			self.places.end(move || drop(raised));
			return;
		};
		match raised {
			Ok(walls) => {
				place.wall = Barrier::Up(walls);
				let waiting: Vec<_> = (place.terminals.iter())
					.filter(|held| matches!(held.shown.stage, Stage::Opening))
					.map(|held| held.shown.id)
					.collect();
				for id in waiting {
					self.run_project_terminal(project, id);
				}
			}
			Err(halt) => {
				place.wall = Barrier::Down;
				for held in &mut place.terminals {
					if matches!(held.shown.stage, Stage::Opening) {
						held.shown.stage = Stage::Failed(halt.clone());
					}
				}
				self.tell_project_terminals(project);
			}
		}
	}

	/// Does nothing while the wall is not up.
	fn run_project_terminal(&mut self, project: ProjectId, id: SessionId) {
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.projects.get(&project))
		else {
			return;
		};
		let Barrier::Up(walls) = &place.wall else {
			return;
		};
		let Some(held) = place.terminals.iter().find(|held| held.shown.id == id) else {
			return;
		};
		let wall = Arc::downgrade(&walls.code);
		let line = held.line.clone();
		let shells = tools.data.join("shells");
		let name = self
			.data
			.world
			.project(project)
			.map(|known| known.name.clone());
		let name = name.unwrap_or_default();
		self.work(
			"terminal",
			move || {
				// It is gone when it was closed meanwhile.
				let wall = wall.upgrade()?;
				Some(terminals::start(&wall, &line, &shells, &name))
			},
			move |state, started| {
				let Some(started) = started else {
					return;
				};
				let mut started = Some(started);
				state.change_project_terminal(project, id, |held| {
					held.shown.stage = match started.take() {
						Some(Ok(opened)) => Stage::Open(opened),
						Some(Err(halt)) => Stage::Failed(halt),
						None => return,
					};
				});
				// It was closed before it started.
				if let Some(Ok(opened)) = started {
					state.places.end(move || drop(opened));
				}
			},
		);
	}

	fn close_project_terminal(&mut self, project: ProjectId, id: SessionId) {
		let Some(place) = self.places.projects.get_mut(&project) else {
			return;
		};
		let Some(at) = place.terminals.iter().position(|held| held.shown.id == id) else {
			return;
		};
		// It has its moment to end before the wall falls.
		if place.terminals.len() == 1 {
			return self.leave_project_terminals(project);
		}
		let held = place.terminals.remove(at);
		self.places
			.end(move || terminals::end(vec![held.shown.stage]));
		self.tell_project_terminals(project);
	}

	/// The project is gone, and nothing runs on in it.
	pub(crate) fn leave_project_terminals(&mut self, project: ProjectId) {
		if let Some(place) = self.places.projects.remove(&project) {
			self.places.end(place.end());
			self.tell_project_terminals(project);
		}
	}

	/// The engine closes.
	pub(super) fn leave_all_project_terminals(&mut self) {
		for (_, place) in std::mem::take(&mut self.places.projects) {
			self.places.end(place.end());
		}
	}

	fn change_project_terminal(
		&mut self,
		project: ProjectId,
		id: SessionId,
		change: impl FnOnce(&mut Held),
	) {
		let held = self.places.projects.get_mut(&project).and_then(|place| {
			let mut terminals = place.terminals.iter_mut();
			terminals.find(|held| held.shown.id == id)
		});
		if let Some(held) = held {
			change(held);
			self.tell_project_terminals(project);
		}
	}

	/// For somebody that has just come.
	pub(super) fn tell_all_project_terminals(&self) {
		for project in self.places.projects.keys() {
			self.tell_project_terminals(*project);
		}
	}

	fn tell_project_terminals(&self, project: ProjectId) {
		let place = self.places.projects.get(&project);
		let held = place.into_iter().flat_map(|place| &place.terminals);
		let shown = held.map(|held| held.shown.clone()).collect();
		let id = TaskId::terminals_of(project);
		self.tell(Update::Terminals(id, shown));
	}
}

pub(super) type ProjectPlaces = HashMap<ProjectId, ProjectPlace>;
