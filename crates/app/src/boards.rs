//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::cell::Cell;

use astreo_engine::{ProjectId, sample};
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Focusable, Global, Window};
use jiff::civil::{Date, date};

use crate::{
	Screen, Workspace,
	screens::project::code::{CodeScreen, FileView},
	state::ProjectPage,
};

/// There while a board is being captured, for the little that is not the same as in a real window.
pub struct Drawing;

impl Global for Drawing {}

pub struct Board {
	/// The name of its drawing.
	pub name: &'static str,
	pub size: (f32, f32),
	pub appearance: Appearance,
	/// The day it is in the drawing, when it says one.
	pub day: Option<Date>,
	/// Leaves the window as it is in the drawing. It runs once what it opens has arrived.
	pub set: fn(&Entity<Workspace>, &mut Window, &mut App),
}

const WINDOW: (f32, f32) = (1440., 900.);

/// Every screen that is built. A part of the app adds its list here.
pub fn all() -> Vec<Board> {
	[task(), code()].into_iter().flatten().collect()
}

fn board(name: &'static str, set: fn(&Entity<Workspace>, &mut Window, &mut App)) -> Board {
	Board {
		name,
		size: WINDOW,
		appearance: Appearance::Dark,
		day: None,
		set,
	}
}

fn task() -> Vec<Board> {
	vec![
		board("Main", |_, _, _| {}),
		Board {
			appearance: Appearance::Light,
			..board("Claro", |_, _, _| {})
		},
		board("Cerrado", |workspace, _, cx| {
			let screen = workspace.read(cx).task(sample::PDF);
			if let Some(screen) = screen {
				screen.update(cx, |screen, cx| screen.set_panel_open(false, cx));
			}
			cx.set_global(ShownHint("toggle-panel".into()));
		}),
	]
}

fn code() -> Vec<Board> {
	// A Thursday: what was done on Monday is of this week.
	const DAY: Date = date(2026, 12, 31);
	vec![
		Board {
			day: Some(DAY),
			..board("Codigo", |workspace, window, cx| {
				open_code(workspace, window, cx, |screen, window, cx| {
					screen.update(cx, |screen, cx| {
						for path in sample::OPEN {
							screen.open(path.into(), window, cx);
						}
						screen.open(sample::OPEN[0].into(), window, cx);
					});
					let file = screen.read(cx).file().unwrap().clone();
					window.focus(&file.focus_handle(cx), cx);
					let was_set = Cell::new(false);
					window
						.observe(&file, cx, move |file, window, cx| {
							if file.read(cx).has_lines() && !was_set.replace(true) {
								choose_lines(&file, window, cx);
							}
						})
						.detach();
				});
			})
		},
		Board {
			day: Some(DAY),
			..board("Historial", |workspace, window, cx| {
				open_code(workspace, window, cx, |screen, window, cx| {
					screen.update(cx, |screen, cx| screen.show_history(window, cx));
					let commit = screen.read(cx).commit().focus_handle(cx);
					window.focus(&commit, cx);
				});
			})
		},
	]
}

/// As when the person asks for a change in some lines.
fn choose_lines(file: &Entity<FileView>, window: &mut Window, cx: &mut App) {
	let code = file.read(cx).code().clone();
	code.update(cx, |code, cx| code.select_rows(4..11, cx));
	let file = file.clone();
	window.defer(cx, move |window, cx| {
		let written = "Corta por la altura de la hoja, no por 12 pasos";
		file.update(cx, |file, cx| file.write(written, window, cx));
	});
}

fn open_code(
	workspace: &Entity<Workspace>,
	window: &mut Window,
	cx: &mut App,
	then: fn(&Entity<CodeScreen>, &mut Window, &mut App),
) {
	let here = Screen::Project(ProjectId(1), ProjectPage::Code);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| state.open(here, cx));
	let workspace = workspace.clone();
	// The window hears that it is in another screen first.
	window.defer(cx, move |window, cx| {
		then(&workspace.read(cx).screen(here).unwrap(), window, cx);
	});
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
