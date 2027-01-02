//! What can be done from the search: the actions of the keyboard that work at this moment.

use astreo_engine::ProjectId;
use astreo_ui::IconName;
use gpui::{Action, App, FocusHandle, Window};

use crate::{
	AppState, Screen,
	actions::{
		About, AddProject, ChooseBackground, FindInChanges, MarkRead, NewTask, NextFile, OpenHelp,
		OpenSettings, PreviousFile, Quit, ReportProblem, SendComments, ShowAudit, ShowChanges,
		ShowFiles, ShowNotices, ShowPreview, ShowTerminal, StopAgent, TogglePanel, ToggleSidebar,
		UndoClose, UseComputer,
	},
	keys,
	screens::{about::NOTICES, task::is_at_work},
	text::{app as words, devices, review, search as text, settings, sidebar, task},
};

pub struct Order {
	/// How its uses are remembered.
	pub key: String,
	pub icon: IconName,
	pub name: String,
	/// The keys that do the same.
	pub keys: Option<String>,
	pub act: Act,
}

pub enum Act {
	StartTask(ProjectId),
	/// It is done where the keyboard was before looking for it.
	Dispatch(fn() -> Box<dyn Action>),
}

/// The ones that can be done now, `before` being where the keyboard was.
pub fn orders(
	state: &AppState,
	before: Option<&FocusHandle>,
	window: &Window,
	cx: &App,
) -> Vec<Order> {
	let in_sight = state.project_in_sight();
	let named = |id| state.world.project(id).map(|project| project.name.clone());
	let mut orders = Vec::new();
	let mut projects: Vec<_> = state.world.projects.iter().collect();
	projects.sort_by_key(|project| Some(project.id) != in_sight);
	for project in projects.into_iter().filter(|project| !project.missing) {
		orders.push(Order {
			key: format!("new-task:{}", project.id.0),
			icon: IconName::Plus,
			name: text::new_task_in(&project.name, cx),
			keys: (Some(project.id) == in_sight)
				.then(|| keys_of(&NewTask, cx))
				.flatten(),
			act: Act::StartTask(project.id),
		});
	}
	let can = |action: fn() -> Box<dyn Action>| {
		before.is_some_and(|before| window.is_action_available_in(&*action(), before, cx))
	};
	let mut dispatch = |icon, name: String, action: fn() -> Box<dyn Action>| {
		orders.push(Order {
			key: action().name().to_owned(),
			icon,
			name,
			keys: keys_of(&*action(), cx),
			act: Act::Dispatch(action),
		});
	};
	// The one of the task in sight, or else of a project where one can open with no task.
	let of_terminal = match (state.screen, state.board.side.in_focus()) {
		(Screen::Task(task), _) | (Screen::Tasks, Some(task)) => {
			state.world.task(task).map(|task| task.project)
		}
		_ => state.project_for_terminal(),
	};
	if let Some(project) = of_terminal.and_then(named)
		&& can(|| Box::new(ShowTerminal))
	{
		let name = text::terminal_in(&project, cx);
		dispatch(IconName::Terminal, name, || Box::new(ShowTerminal));
	}
	if let Screen::Task(task) = state.screen
		&& is_at_work(&state.desk(task))
		&& can(|| Box::new(StopAgent))
	{
		let name = text::stop_agent(cx).to_owned();
		dispatch(IconName::Stop, name, || Box::new(StopAgent));
	}
	if let Screen::Task(task) = state.screen
		&& state.review(task).notes.iter().any(|note| !note.sent)
		&& can(|| Box::new(SendComments))
	{
		let name = settings::send_comments(cx).to_owned();
		dispatch(IconName::Comment, name, || Box::new(SendComments));
	}
	let of_the_screen: [(IconName, &str, fn() -> Box<dyn Action>); 9] = [
		(IconName::Branch, task::changes(cx), || {
			Box::new(ShowChanges)
		}),
		(IconName::Audit, task::audit(cx), || Box::new(ShowAudit)),
		(IconName::Folder, task::project_files(cx), || {
			Box::new(ShowFiles)
		}),
		(IconName::Globe, task::preview(cx), || Box::new(ShowPreview)),
		(IconName::Panel, text::toggle_panel(cx), || {
			Box::new(TogglePanel)
		}),
		(IconName::Unfold, text::next_file(cx), || Box::new(NextFile)),
		(IconName::Unfold, text::previous_file(cx), || {
			Box::new(PreviousFile)
		}),
		(IconName::Check, text::mark_read(cx), || Box::new(MarkRead)),
		(IconName::Search, review::search_changes(cx), || {
			Box::new(FindInChanges)
		}),
	];
	for (icon, name, action) in of_the_screen {
		if can(action) {
			dispatch(icon, name.to_owned(), action);
		}
	}
	if let Some(closed) = &state.closed {
		let name = text::reopen(&closed.title, cx);
		dispatch(IconName::Undo, name, || Box::new(UndoClose));
	}
	let sidebar = if state.sidebar_open {
		text::hide_sidebar(cx)
	} else {
		text::show_sidebar(cx)
	};
	dispatch(IconName::Sidebar, sidebar.to_owned(), || {
		Box::new(ToggleSidebar)
	});
	let mut of_the_app: Vec<(IconName, &str, fn() -> Box<dyn Action>)> = vec![
		(IconName::Settings, text::open_settings(cx), || {
			Box::new(OpenSettings)
		}),
		(IconName::Close, text::quit(cx), || Box::new(Quit)),
		(IconName::Folder, sidebar::add_project(cx), || {
			Box::new(AddProject)
		}),
		(IconName::Devices, devices::use_another(cx), || {
			Box::new(UseComputer)
		}),
	];
	if state.screen != Screen::Welcome {
		of_the_app.push((IconName::Palette, text::background(cx), || {
			Box::new(ChooseBackground)
		}));
	}
	of_the_app.push((IconName::Question, words::about(cx), || Box::new(About)));
	if !NOTICES.is_empty() {
		of_the_app.push((IconName::Note, words::notices(cx), || Box::new(ShowNotices)));
	}
	of_the_app.push((IconName::Globe, words::on_github(cx), || Box::new(OpenHelp)));
	of_the_app.push((IconName::Warning, words::report(cx), || {
		Box::new(ReportProblem)
	}));
	for (icon, name, action) in of_the_app {
		dispatch(icon, name.to_owned(), action);
	}
	orders
}

fn keys_of(action: &dyn Action, cx: &App) -> Option<String> {
	keys::of(action.name(), cx).map(|keys| keys::joined(&keys))
}
