//! The terminals of a task: what the person runs in its copy, behind the same wall as its agent, or in
//! the box apart when the project is of others.

use std::{
	ffi::OsString,
	io::ErrorKind,
	path::Path,
	sync::Arc,
	thread,
	time::{Duration, Instant},
};

use super::{Barrier, Folders, Halt, shell};
use crate::{
	TaskId, Update,
	engine::State,
	sandbox::{Enclosure, WallError},
	terminal::{Opened, Session, SessionId, Size, Stage, StartError, Terminal, TerminalCommand},
};

/// Until the window says how much room there is.
const FIRST: Size = Size {
	columns: 80,
	rows: 24,
	cell_width: 8,
	cell_height: 19,
};

/// What a program has to leave by itself when its terminal closes.
const GRACE: Duration = Duration::from_secs(1);

pub(super) struct Held {
	pub shown: Session,
	/// The program and its arguments. The person's shell when it is empty.
	pub line: Arc<[OsString]>,
}

impl State {
	pub(crate) fn terminal_command(&mut self, task: TaskId, command: TerminalCommand) {
		if let Some(project) = task.terminals_project() {
			return self.project_terminal_command(project, command);
		}
		match command {
			TerminalCommand::Open => _ = self.open_terminal(task, None, Vec::new()),
			TerminalCommand::Rename(id, name) => self.change_terminal(task, id, |held| {
				let name = name.trim();
				held.shown.name = (!name.is_empty()).then(|| name.into());
			}),
			TerminalCommand::Close(id) => self.close_terminal(task, id),
			TerminalCommand::Again(id) => {
				let mut old = None;
				self.change_terminal(task, id, |held| {
					if !matches!(held.shown.stage, Stage::Opening) {
						old = Some(std::mem::replace(&mut held.shown.stage, Stage::Opening));
					}
				});
				if let Some(old) = old {
					self.places.end(move || end(vec![old]));
					self.raise_wall(task);
					self.run_terminal(task, id);
				}
			}
		}
	}

	/// Opens a terminal in the copy of a task, which doesn't need an agent at work. It runs `line`, a
	/// program and its arguments, or the person's shell when there is none.
	pub(crate) fn open_terminal(
		&mut self,
		task: TaskId,
		name: Option<&str>,
		line: Vec<OsString>,
	) -> Option<SessionId> {
		self.places.tools.as_ref()?;
		let id = SessionId(self.places.sessions + 1);
		let place = self.place(task)?;
		let number = (1..)
			.find(|number| {
				let mut others = place.terminals.iter();
				!others.any(|held| held.shown.number == *number)
			})
			.unwrap_or_default();
		place.terminals.push(Held {
			shown: Session {
				id,
				name: name.map(Arc::from),
				number,
				stage: Stage::Opening,
			},
			line: line.into(),
		});
		self.places.sessions = id.0;
		self.tell_terminals(task);
		self.raise_wall(task);
		self.run_terminal(task, id);
		Some(id)
	}

	/// The wall is up: those that were waiting for it start.
	pub(super) fn run_terminals(&mut self, task: TaskId) {
		let waiting: Vec<_> = self
			.places
			.of
			.get(&task)
			.iter()
			.flat_map(|place| &place.terminals)
			.filter(|held| matches!(held.shown.stage, Stage::Opening))
			.map(|held| held.shown.id)
			.collect();
		for id in waiting {
			self.run_terminal(task, id);
		}
	}

	/// The wall is not coming.
	pub(super) fn fail_terminals(&mut self, task: TaskId, halt: &Halt) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let mut has_failed = false;
		for held in &mut place.terminals {
			if matches!(held.shown.stage, Stage::Opening) {
				held.shown.stage = Stage::Failed(halt.clone());
				has_failed = true;
			}
		}
		if has_failed {
			self.tell_terminals(task);
		}
	}

	/// Does nothing while the wall is not up.
	fn run_terminal(&mut self, task: TaskId, id: SessionId) {
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.of.get(&task)) else {
			return;
		};
		let (Barrier::Up(walls), Some(copy)) = (&place.wall, &place.kept.copy) else {
			return;
		};
		let Some(held) = place.terminals.iter().find(|held| held.shown.id == id) else {
			return;
		};
		let wall = Arc::downgrade(&walls.code);
		let line = held.line.clone();
		let branch = copy.branch.clone();
		let shells = Folders::new(tools.data.clone(), task).shells;
		self.work(
			"terminal",
			move || {
				// It is gone when the task was closed meanwhile.
				let wall = wall.upgrade()?;
				Some(start(&wall, &line, &shells, &branch))
			},
			move |state, started| {
				let Some(started) = started else {
					return;
				};
				let mut started = Some(started);
				state.change_terminal(task, id, |held| {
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

	/// Whether something that was started in a terminal, of a task or of a project, goes on.
	pub(crate) fn runs_in_a_terminal(&self) -> bool {
		let tasks = self.places.of.values().flat_map(|place| &place.terminals);
		let projects = self.places.projects.values();
		tasks
			.chain(projects.flat_map(|place| &place.terminals))
			.any(|held| match &held.shown.stage {
				Stage::Opening => true,
				Stage::Open(opened) => opened.terminal.is_at_it(),
				Stage::Failed(_) => false,
			})
	}

	/// Those where something runs, or ran.
	pub(crate) fn terminals_of(&self, task: TaskId) -> Vec<Arc<Terminal>> {
		let place = self.places.of.get(&task);
		let held = place.into_iter().flat_map(|place| &place.terminals);
		held.filter_map(|held| match &held.shown.stage {
			Stage::Open(opened) => Some(opened.terminal.clone()),
			Stage::Opening | Stage::Failed(_) => None,
		})
		.collect()
	}

	fn close_terminal(&mut self, task: TaskId, id: SessionId) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let Some(at) = place.terminals.iter().position(|held| held.shown.id == id) else {
			return;
		};
		let held = place.terminals.remove(at);
		self.places.end(move || end(vec![held.shown.stage]));
		self.tell_terminals(task);
	}

	fn change_terminal(&mut self, task: TaskId, id: SessionId, change: impl FnOnce(&mut Held)) {
		let held = self.places.of.get_mut(&task).and_then(|place| {
			let mut terminals = place.terminals.iter_mut();
			terminals.find(|held| held.shown.id == id)
		});
		if let Some(held) = held {
			change(held);
			self.tell_terminals(task);
		}
	}

	/// How each place is, for somebody that has just come.
	pub(crate) fn tell_places(&self) {
		for (task, place) in &self.places.of {
			self.tell(Update::Desk(*task, place.desk.clone()));
			self.tell_terminals(*task);
		}
		self.tell_all_project_terminals();
	}

	pub(super) fn tell_terminals(&self, task: TaskId) {
		let Some(place) = self.places.of.get(&task) else {
			return;
		};
		let shown = place.terminals.iter().map(|held| held.shown.clone());
		self.tell(Update::Terminals(task, shown.collect()));
	}
}

pub(super) fn start(
	wall: &Enclosure,
	line: &[OsString],
	shells: &Path,
	branch: &str,
) -> Result<Opened, Halt> {
	let command = match line {
		[program, arguments @ ..] => wall.command(program, arguments),
		[] => shell::command(wall, shells, branch),
	};
	let command = command.map_err(|error| match error {
		// The wall is up: it is what was asked for that is not there.
		WallError::NoProgram(_) => Halt::Terminal(ErrorKind::NotFound),
		error => Halt::Wall(error),
	})?;
	let (terminal, screens) = Terminal::start(command, FIRST).map_err(
		|(StartError::Terminal(error) | StartError::Command(error))| Halt::Terminal(error.kind()),
	)?;
	Ok(Opened {
		terminal: Arc::new(terminal),
		screens,
	})
}

/// Ends what runs in them, which has a moment to do it by itself. The window may still have them.
pub(super) fn end(terminals: Vec<Stage>) {
	let open: Vec<_> = terminals
		.into_iter()
		.filter_map(|stage| match stage {
			Stage::Open(opened) => Some(opened),
			Stage::Opening | Stage::Failed(_) => None,
		})
		.collect();
	for opened in &open {
		opened.terminal.close();
	}
	let start = Instant::now();
	while open.iter().any(|opened| !opened.screens.is_closed()) && start.elapsed() < GRACE {
		thread::sleep(Duration::from_millis(5));
	}
}
