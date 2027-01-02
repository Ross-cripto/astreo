//! What can be got to from the keyboard, kept ready so looking for it waits for nothing.

use std::{collections::HashMap, sync::Arc};

use astreo_engine::{
	BoardCommand, Bot, BotId, Command, Origin, Project, ProjectId, Reach, Reached, Task, TaskId,
	reach::{AtHand, Beside, Brought, Dropped, ProjectFile, Who},
};
use astreo_ui::IconName;
use gpui::{AppContext, Context, SharedString, TaskExt};

use crate::{
	AppState, Changed, ProjectPage, Screen, SettingsPage,
	find::{Label, Recent, Shelf},
	screens::search::orders::Order,
};

/// Something that can be found.
#[derive(Clone)]
pub enum Thing {
	Project(Arc<Project>),
	Task(Arc<Task>),
	/// One that is not in its project any more.
	Closed(Arc<Task>),
	File(FileAt),
	Bot(Arc<Bot>),
	Setting(Arc<Setting>),
	/// Something to do.
	Order(Arc<Order>),
	/// What only a message can use.
	Bring(Brought),
}

/// A page of the settings, or something that is changed in one.
pub struct Setting {
	pub page: SettingsPage,
	pub icon: IconName,
	pub name: SharedString,
	/// The name of its page, if it is not the page.
	pub inside: Option<SharedString>,
}

/// A file in the list of its project, which it shares with the rest.
#[derive(Clone)]
pub struct FileAt {
	pub project: ProjectId,
	files: Arc<[ProjectFile]>,
	index: u32,
}

impl FileAt {
	pub fn file(&self) -> &ProjectFile {
		&self.files[self.index as usize]
	}

	/// Its folder, without the last slash, and its name.
	pub fn parts(&self) -> (&str, &str) {
		let path = &*self.file().path;
		path.rsplit_once('/').unwrap_or(("", path))
	}
}

impl Thing {
	/// How its uses are remembered. It is the same after closing the app.
	pub fn key(&self) -> String {
		match self {
			Self::Project(project) => key_of_project(project.id),
			Self::Task(task) | Self::Closed(task) => key_of_task(task.id),
			Self::File(at) => key_of_file(at.project, &at.file().path),
			Self::Bot(bot) => key_of_bot(bot.id),
			Self::Setting(setting) => match setting.inside {
				Some(_) => format!("setting:{:?}:{}", setting.page, setting.name),
				None => format!("setting:{:?}", setting.page),
			},
			Self::Order(order) => format!("order:{}", order.key),
			Self::Bring(Brought::Bot { who, .. }) => match who {
				Who::Bot(id) => key_of_bot(*id),
				Who::Agent(id) => format!("agent:{}", id.0),
			},
			Self::Bring(_) => String::new(),
		}
	}
}

pub fn key_of_project(id: ProjectId) -> String {
	format!("project:{}", id.0)
}

pub fn key_of_task(id: TaskId) -> String {
	format!("task:{}", id.0)
}

pub fn key_of_bot(id: BotId) -> String {
	format!("bot:{}", id.0)
}

pub fn key_of_file(project: ProjectId, path: &str) -> String {
	format!("file:{}:{path}", project.0)
}

/// Nothing for the ones that are always at hand.
pub fn key_of_screen(screen: Screen) -> String {
	match screen {
		Screen::Project(project, _) => key_of_project(project),
		Screen::Task(task) => key_of_task(task),
		Screen::Bot(bot) => key_of_bot(bot),
		_ => String::new(),
	}
}

#[derive(Default)]
pub struct AtReach {
	pub recent: Arc<Recent>,
	/// The last closed first.
	pub closed: Arc<[Arc<Task>]>,
	files: HashMap<Beside, Files>,
	at_hand: HashMap<TaskId, Arc<AtHand>>,
	/// The file that was chosen last, until the code of its project shows it.
	file: Option<(ProjectId, String)>,
	/// The lines of the last file that was asked for.
	pub lines: Option<LinesOf>,
	copied: HashMap<u64, Option<Brought>>,
	tickets: u64,
	/// A task that opens as soon as it is in the world.
	awaited: Option<TaskId>,
}

pub struct LinesOf {
	pub beside: Beside,
	pub path: String,
	pub lines: Option<Arc<[astreo_engine::CodeText]>>,
}

struct Files {
	list: Arc<[ProjectFile]>,
	shelf: Arc<Shelf<Thing>>,
}

impl AtReach {
	/// The files of a project, or those of the copy of a task, to look for one. Nothing until they
	/// have been read.
	pub fn files(&self, beside: Beside) -> Option<Arc<Shelf<Thing>>> {
		Some(self.files.get(&beside)?.shelf.clone())
	}

	pub fn at_hand(&self, task: TaskId) -> Arc<AtHand> {
		self.at_hand.get(&task).cloned().unwrap_or_default()
	}

	/// The file that was chosen in a project, for the one that shows it.
	pub fn take_file(&mut self, project: ProjectId) -> Option<String> {
		let (_, path) = self.file.take_if(|(of, _)| *of == project)?;
		Some(path)
	}
}

impl AppState {
	pub(crate) fn apply_reached(&mut self, reached: Reached, cx: &mut Context<Self>) {
		match reached {
			Reached::Lately(lately) => self.reach.recent = Arc::new(Recent::new(&lately)),
			Reached::Closed(closed) => self.reach.closed = closed,
			Reached::Files(beside, list) => return self.shelve(beside, list, cx),
			Reached::AtHand(task, at_hand) => {
				self.reach.at_hand.insert(task, at_hand);
			}
			Reached::Lines {
				beside,
				path,
				lines,
			} => {
				self.reach.lines = Some(LinesOf {
					beside,
					path,
					lines,
				});
			}
			Reached::Copied { ticket, brought } => {
				self.reach.copied.insert(ticket, brought);
			}
		}
		cx.emit(Changed::Reach);
	}

	/// Reads the names of the files apart, as a project can have a hundred thousand.
	fn shelve(&mut self, beside: Beside, list: Arc<[ProjectFile]>, cx: &mut Context<Self>) {
		let project = match beside {
			Beside::Project(project) => Some(project),
			Beside::Task(task) => self.world.task(task).map(|task| task.project),
			Beside::Nothing => None,
		};
		let Some(project) = project else {
			return;
		};
		let before = self
			.reach
			.files
			.get(&beside)
			.map(|files| files.list.clone());
		let read = cx.background_spawn(async move {
			if before.is_some_and(|before| before == list) {
				return None;
			}
			let shelf = Arc::new(shelf_of(project, &list));
			Some(Files { list, shelf })
		});
		cx.spawn(async move |state, cx| {
			let Some(files) = read.await else {
				return Ok(());
			};
			state.update(cx, |state, cx| {
				state.reach.files.insert(beside, files);
				cx.emit(Changed::Reach);
			})
		})
		.detach_and_log_err(cx);
	}

	/// The project the person is looking at, or else the one where a task would start.
	pub fn project_in_sight(&self) -> Option<ProjectId> {
		self.project_on_screen()
			.or_else(|| self.home_project().map(|project| project.id))
	}

	/// The one where a terminal can open with no task: only one of the person, whose folder is
	/// there.
	pub fn project_for_terminal(&self) -> Option<ProjectId> {
		let project = self.world.project(self.project_in_sight()?)?;
		(project.origin == Origin::Own && !project.missing).then_some(project.id)
	}

	/// Goes where a task starts with that written, after what was waiting there.
	pub fn write_task(&mut self, project: ProjectId, text: String, cx: &mut Context<Self>) {
		let mut draft = self.draft(project);
		if !draft.is_empty() {
			draft.push_str("\n");
		}
		draft.push_str(&text);
		self.set_draft(project, draft);
		self.start_in(project, cx);
	}

	/// Puts a closed task in its project again, and opens it.
	pub fn reopen(&mut self, task: TaskId) {
		self.reach.awaited = Some(task);
		self.send(Command::Board(BoardCommand::Reopen(task)));
	}

	pub(crate) fn open_awaited(&mut self, cx: &mut Context<Self>) {
		let there = |task: &mut TaskId| self.world.task(*task).is_some();
		if let Some(task) = self.reach.awaited.take_if(there) {
			self.open(Screen::Task(task), cx);
		}
	}

	/// Keeps what was pasted or dropped on a message. The number is to ask for it with
	/// [`take_copied`](Self::take_copied).
	pub fn copy(&mut self, beside: Beside, what: Dropped) -> u64 {
		self.reach.tickets += 1;
		let ticket = self.reach.tickets;
		self.send(Command::Reach(Reach::Copy {
			beside,
			ticket,
			what,
		}));
		ticket
	}

	/// Nothing while it is not there yet, and nothing inside when it could not be kept.
	pub fn take_copied(&mut self, ticket: u64) -> Option<Option<Brought>> {
		self.reach.copied.remove(&ticket)
	}

	/// Shows a file in the code of its project.
	pub fn open_file(&mut self, project: ProjectId, path: String, cx: &mut Context<Self>) {
		self.reach.file = Some((project, path));
		self.open(Screen::Project(project, ProjectPage::Code), cx);
		cx.emit(Changed::Reach);
	}

	pub fn used(&self, key: String) {
		if !key.is_empty() {
			self.send(Command::Reach(Reach::Used(key)));
		}
	}
}

fn shelf_of(project: ProjectId, files: &Arc<[ProjectFile]>) -> Shelf<Thing> {
	let mut shelf = Shelf::default();
	for (index, file) in files.iter().enumerate() {
		let at = FileAt {
			project,
			files: files.clone(),
			index: index as u32,
		};
		let name = file.path.rsplit('/').next().unwrap_or_default();
		let label = Label {
			name,
			more: &file.path,
			key: &key_of_file(project, &file.path),
			rank: name.len() as u32,
		};
		shelf.add(label, Thing::File(at));
	}
	shelf
}
