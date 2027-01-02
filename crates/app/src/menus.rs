//! The menu bar of macOS. Linux has none, and there these actions answer only to their keys.

use astreo_ui::field_actions;
use gpui::{App, Menu, MenuItem, OsAction, SystemMenuType, Window};

use crate::{
	actions::{
		About, AddProject, CloseWindow, HideApp, HideOthers, Minimize, NewTask, OpenHelp,
		OpenSettings, Quit, ReportProblem, Search, ShowAll, ShowNotices, TogglePanel,
		ToggleSidebar, Zoom,
	},
	keys::Keys,
	text::{self, Language, app as words},
	window,
};

/// The system shows them over the window or at the top of the screen.
pub const HAS_BAR: bool = cfg!(target_os = "macos");

pub fn init(cx: &mut App) {
	cx.on_action(|_: &HideApp, cx| cx.hide());
	cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
	cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
	cx.on_action(|_: &CloseWindow, cx| in_window(cx, window::close));
	cx.on_action(|_: &Minimize, cx| in_window(cx, |window, _| window.minimize_window()));
	cx.on_action(|_: &Zoom, cx| in_window(cx, |window, _| window.zoom_window()));
	cx.on_action(|_: &OpenHelp, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY")));
	cx.on_action(|_: &ReportProblem, cx| {
		cx.open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"));
	});
	cx.observe_global::<Language>(set).detach();
	// Each item says its keys, which the person can change.
	cx.observe_global::<Keys>(set).detach();
	set(cx);
}

fn in_window(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
	// The window is busy while it hands out the action, so this waits for it.
	cx.defer(move |cx| {
		if let Some(window) = cx.active_window() {
			window.update(cx, |_, window, cx| act(window, cx)).ok();
		}
	});
}

fn set(cx: &mut App) {
	cx.set_menus(menus(cx));
}

fn menus(cx: &App) -> Vec<Menu> {
	let language = text::language(cx);
	let mut help = vec![
		MenuItem::action(words::on_github(cx), OpenHelp),
		MenuItem::action(words::report(cx), ReportProblem),
	];
	if !crate::screens::about::NOTICES.is_empty() {
		help.push(MenuItem::separator());
		help.push(MenuItem::action(words::notices(cx), ShowNotices));
	}
	vec![
		// macOS shows the name of the bundle for the first one.
		Menu::new("Astreo").items([
			MenuItem::action(words::about(cx), About),
			MenuItem::separator(),
			MenuItem::action(words::settings(cx), OpenSettings),
			MenuItem::separator(),
			MenuItem::os_submenu(words::services(cx), SystemMenuType::Services),
			MenuItem::separator(),
			MenuItem::action(words::hide(cx), HideApp),
			MenuItem::action(words::hide_others(cx), HideOthers),
			MenuItem::action(words::show_all(cx), ShowAll),
			MenuItem::separator(),
			MenuItem::action(words::quit(cx), Quit),
		]),
		Menu::new(words::file(cx)).items([
			MenuItem::action(words::new_task(cx), NewTask),
			MenuItem::action(words::add_project(cx), AddProject),
			MenuItem::separator(),
			MenuItem::action(words::close_window(cx), CloseWindow),
		]),
		Menu::new(words::edit(cx)).items([
			MenuItem::os_action(words::undo(cx), field_actions::Undo, OsAction::Undo),
			MenuItem::os_action(words::redo(cx), field_actions::Redo, OsAction::Redo),
			MenuItem::separator(),
			MenuItem::os_action(words::cut(cx), field_actions::Cut, OsAction::Cut),
			MenuItem::os_action(words::copy(cx), field_actions::Copy, OsAction::Copy),
			MenuItem::os_action(words::paste(cx), field_actions::Paste, OsAction::Paste),
			MenuItem::os_action(
				words::select_all(cx),
				field_actions::SelectAll,
				OsAction::SelectAll,
			),
		]),
		Menu::new(words::view(cx)).items([
			MenuItem::action(words::search(cx), Search),
			MenuItem::separator(),
			MenuItem::action(words::toggle_sidebar(cx), ToggleSidebar),
			MenuItem::action(words::toggle_panel(cx), TogglePanel),
		]),
		// The platform finds the menu of windows by its English name.
		Menu::new(match language {
			Language::English => "Window",
			Language::Spanish => words::window(cx),
		})
		.items([
			MenuItem::action(words::minimize(cx), Minimize),
			MenuItem::action(words::zoom(cx), Zoom),
		]),
		Menu::new(words::help(cx)).items(help),
	]
}

#[cfg(test)]
mod tests {
	use gpui::TestAppContext;

	use super::*;

	/// A menu that says one thing and does another is worse than none.
	#[gpui::test]
	fn every_menu_has_its_items_in_both_languages(cx: &mut TestAppContext) {
		for language in [Language::English, Language::Spanish] {
			cx.update(|cx| {
				text::set_language(language, cx);
				let menus = menus(cx);
				assert_eq!(menus.len(), 6);
				assert!(menus.iter().all(|menu| !menu.items.is_empty()));
			});
		}
	}
}
