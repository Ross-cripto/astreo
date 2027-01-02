//! What can fill the main area, or go over it. One file, or one folder, per screen.

use gpui::{AnyView, App, AppContext, Entity, FocusHandle, Focusable, Render, Window};

use crate::{
	AppState, Screen,
	state::{Layer, ProjectPage},
};

pub mod about;
pub mod backgrounds;
pub mod board;
pub mod bots;
pub mod folders;
pub mod home;
pub mod joining;
pub mod project;
mod project_terminal;
pub mod search;
pub mod settings;
pub mod task;
pub mod tasks;
pub mod welcome;

/// Makes the view of a screen. It is kept while the app is open, so a screen the person comes back
/// to is as they left it.
pub fn build(
	screen: Screen,
	state: &Entity<AppState>,
	window: &mut Window,
	cx: &mut App,
) -> AnyView {
	let state = state.clone();
	match screen {
		Screen::Home => cx.new(|cx| home::HomeScreen::new(state, window, cx)).into(),
		Screen::Task(id) => cx
			.new(|cx| task::TaskScreen::new(id, state, window, cx))
			.into(),
		Screen::Tasks => cx
			.new(|cx| tasks::TasksScreen::new(state, window, cx))
			.into(),
		Screen::Board => cx
			.new(|cx| board::BoardScreen::new(state, window, cx))
			.into(),
		Screen::Project(id, ProjectPage::Summary) => cx
			.new(|cx| project::summary::SummaryScreen::new(id, state, window, cx))
			.into(),
		Screen::Project(id, ProjectPage::Tasks) => cx
			.new(|cx| project::tasks::ProjectTasksScreen::new(id, state, window, cx))
			.into(),
		Screen::Project(id, ProjectPage::Code) => cx
			.new(|cx| project::code::CodeScreen::new(id, state, window, cx))
			.into(),
		Screen::Project(id, ProjectPage::Harness) => cx
			.new(|cx| project::harness::HarnessScreen::new(id, state, window, cx))
			.into(),
		Screen::Today => cx
			.new(|cx| bots::today::TodayScreen::new(state, window, cx))
			.into(),
		Screen::Agents => cx
			.new(|cx| bots::agents::AgentsScreen::new(state, window, cx))
			.into(),
		Screen::Market(page) => cx
			.new(|cx| bots::market::MarketScreen::new(page, state, window, cx))
			.into(),
		Screen::Bot(id) => cx
			.new(|cx| bots::chat::BotScreen::new(id, state, window, cx))
			.into(),
		Screen::Backgrounds => cx
			.new(|cx| backgrounds::BackgroundsScreen::new(state, window, cx))
			.into(),
		Screen::Welcome => cx
			.new(|cx| welcome::WelcomeScreen::new(state, window, cx))
			.into(),
	}
}

/// Makes what goes over the screen, and says where the keyboard goes.
pub fn build_layer(
	layer: Layer,
	state: &Entity<AppState>,
	window: &mut Window,
	cx: &mut App,
) -> (AnyView, FocusHandle) {
	fn with_focus<V: Render + Focusable>(view: Entity<V>, cx: &App) -> (AnyView, FocusHandle) {
		let focus = view.focus_handle(cx);
		(view.into(), focus)
	}
	let state = state.clone();
	match layer {
		Layer::About => with_focus(cx.new(|cx| about::About::new(state, cx)), cx),
		Layer::Notices => with_focus(cx.new(|cx| about::Notices::new(state, window, cx)), cx),
		Layer::Search => with_focus(cx.new(|cx| search::Search::new(state, window, cx)), cx),
		Layer::Join => with_focus(cx.new(|cx| joining::Joining::new(state, window, cx)), cx),
		Layer::TakeAgents => with_focus(cx.new(|cx| joining::TakeAgents::new(state, cx)), cx),
		Layer::Folders(project) => with_focus(
			cx.new(|cx| folders::ChooseFolder::new(project, state, cx)),
			cx,
		),
		Layer::ProjectTerminal(project) => with_focus(
			cx.new(|cx| project_terminal::ProjectTerminal::new(project, state, window, cx)),
			cx,
		),
		Layer::Settings(page) => with_focus(
			cx.new(|cx| settings::SettingsView::new(page, state, window, cx)),
			cx,
		),
	}
}
