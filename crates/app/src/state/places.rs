//! Where the person is: the screens, what is over them and the column at the left.

use std::sync::Arc;

use astreo_engine::{
	BotId, Command, Place, Project, ProjectId, TaskId, Welcome, World, bots::BotCommand,
};
use gpui::Context;

use super::{AppState, Changed};
use crate::reach::key_of_screen;

/// What the main area shows. A new screen is a variant here, a file in `screens` and its arm in
/// [`screens::build`](crate::screens::build).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
	/// Where a task starts.
	#[default]
	Home,
	Task(TaskId),
	/// Several tasks side by side.
	Tasks,
	/// Every task of every project.
	Board,
	Project(ProjectId, ProjectPage),
	Today,
	Agents,
	Market(MarketPage),
	Bot(BotId),
	/// Every picture that can go behind the window.
	Backgrounds,
	/// The first time, which takes the whole window.
	Welcome,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProjectPage {
	#[default]
	Summary,
	Tasks,
	Code,
	Harness,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarketPage {
	#[default]
	Front,
	/// The agents this person already had in their computers.
	Yours,
}

/// What can be over the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
	Search,
	Settings(SettingsPage),
	About,
	/// The licenses of everything Astreo is built with.
	Notices,
	/// Using the projects of another computer.
	Join,
	/// Whether the agents of this computer go to the one that is used.
	TakeAgents,
	/// A folder of the computer that is used: where that project is now, or one to add.
	Folders(Option<ProjectId>),
	/// The terminals of a project, when no task is in sight.
	ProjectTerminal(ProjectId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
	#[default]
	General,
	Look,
	Notices,
	Keys,
	Usage,
	Harness,
	Permissions,
	Limits,
	Memory,
	Secrets,
	Computer,
	Devices,
}

/// What the column at the left lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
	#[default]
	Projects,
	Bots,
}

impl ProjectPage {
	/// What opens with a click on a project: where its first task starts, while it has none.
	pub fn first_of(project: &Project) -> Self {
		if project.tasks.is_empty() {
			Self::Tasks
		} else {
			Self::default()
		}
	}
}

fn is_in(world: &World, screen: Screen) -> bool {
	match screen {
		Screen::Task(task) => world.task(task).is_some(),
		Screen::Project(project, _) => world.project(project).is_some(),
		Screen::Bot(bot) => world.bot(bot).is_some(),
		_ => true,
	}
}

impl AppState {
	/// Goes to a folder that was just added, or to the project it already was.
	pub(super) fn show_added(&mut self, id: ProjectId, cx: &mut Context<Self>) {
		let Some(project) = self.world.project(id) else {
			return;
		};
		match self.screen {
			// It says by itself what comes after.
			Screen::Welcome => {}
			Screen::Home if self.world.projects.len() > 1 => self.start_in(id, cx),
			_ => {
				let page = ProjectPage::first_of(project);
				self.open(Screen::Project(id, page), cx);
			}
		}
	}

	/// Whether what a screen is about is still there.
	pub(crate) fn exists(&self, screen: Screen) -> bool {
		if screen == Screen::Welcome {
			return self.settings.welcome != Welcome::Done;
		}
		is_in(&self.world, screen)
	}

	/// Whether it is there or can still be brought back.
	pub(crate) fn may_come_back(&self, screen: Screen) -> bool {
		let closed = self.closed.iter();
		let removed = self.world.removed.iter();
		is_in(&self.world, screen)
			|| closed
				.map(|task| task.id)
				.any(|id| screen == Screen::Task(id))
			|| removed.into_iter().any(|project| match screen {
				Screen::Project(id, _) => project.id == id,
				Screen::Task(id) => project.tasks.iter().any(|task| task.id == id),
				_ => false,
			})
	}

	pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		self.to_send.take_if(|task| screen != Screen::Task(*task));
		if self.screen == screen {
			return;
		}
		if let Screen::Task(task) = screen {
			self.send(Command::OpenTask(task));
		}
		match screen {
			Screen::Bot(bot) => self.send_bots(BotCommand::Open(bot)),
			_ if matches!(self.screen, Screen::Bot(_)) => self.send_bots(BotCommand::Leave),
			_ => {}
		}
		if screen == Screen::Home
			&& let Some(project) = self.project_on_screen()
		{
			self.home_project = Some(project);
		}
		if let Some(place) = place_of(screen) {
			self.send(Command::RememberPlace(place));
		}
		if screen == Screen::Backgrounds {
			self.behind.came_from = self.screen;
		}
		self.show_background_menu(false, cx);
		self.screen = screen;
		self.used(key_of_screen(screen));
		cx.emit(Changed::Screen);
	}

	pub(crate) fn project_on_screen(&self) -> Option<ProjectId> {
		match self.screen {
			Screen::Task(task) => Some(self.world.task(task)?.project),
			Screen::Project(project, _) => Some(project),
			_ => None,
		}
	}

	/// Goes where a task starts, with that project chosen.
	pub fn start_in(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		self.open(Screen::Home, cx);
		self.home_project = Some(project);
		cx.emit(Changed::Start);
	}

	/// The project a task starts in: the one the person chose or came from, or else the one where
	/// something happened last.
	pub fn home_project(&self) -> Option<&Arc<Project>> {
		let last = |project: &Arc<Project>| project.tasks.iter().map(|task| task.changed_at).max();
		self.home_project
			.and_then(|id| self.world.project(id))
			.or_else(|| {
				// The first one wins when nothing has happened in any.
				self.world.projects.iter().rev().max_by_key(|p| last(p))
			})
	}

	/// Puts something over the screen, or takes away what there is.
	pub fn show_layer(&mut self, layer: Option<Layer>, cx: &mut Context<Self>) {
		if self.layer != layer {
			if layer != Some(Layer::Settings(SettingsPage::Permissions)) {
				self.permissions_of = None;
			}
			self.layer = layer;
			cx.emit(Changed::Layer);
		}
	}

	pub fn show_side(&mut self, side: Side, cx: &mut Context<Self>) {
		if self.side != side {
			self.side = side;
			cx.emit(Changed::Layout);
		}
	}

	/// Opens what the agents have to ask in one project.
	pub fn open_permissions(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		self.permissions_of = Some(project);
		self.show_layer(Some(Layer::Settings(SettingsPage::Permissions)), cx);
	}

	/// Goes from what one project has of its own to what holds in all.
	pub fn leave_project_permissions(&mut self, cx: &mut Context<Self>) {
		if self.permissions_of.take().is_some() {
			cx.emit(Changed::Settings);
		}
	}

	pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
		self.sidebar_open = !self.sidebar_open;
		cx.emit(Changed::Layout);
	}
}

/// The screen the engine keeps as the last place, if it is one to come back to.
fn place_of(screen: Screen) -> Option<Place> {
	Some(match screen {
		Screen::Home => Place::Home,
		Screen::Task(task) => Place::Task(task),
		Screen::Tasks => Place::Tasks,
		Screen::Board => Place::Board,
		Screen::Project(project, _) => Place::Project(project),
		Screen::Today => Place::Today,
		Screen::Agents => Place::Agents,
		Screen::Market(_) => Place::Market,
		Screen::Bot(bot) => Place::Bot(bot),
		Screen::Backgrounds | Screen::Welcome => return None,
	})
}

pub(super) fn screen_of(place: Place) -> Screen {
	match place {
		Place::Home => Screen::Home,
		Place::Task(task) => Screen::Task(task),
		Place::Tasks => Screen::Tasks,
		Place::Board => Screen::Board,
		Place::Project(project) => Screen::Project(project, ProjectPage::default()),
		Place::Today => Screen::Today,
		Place::Agents => Screen::Agents,
		Place::Market => Screen::Market(MarketPage::default()),
		Place::Bot(bot) => Screen::Bot(bot),
	}
}
