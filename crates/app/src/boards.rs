//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use astreo_engine::sample;
use astreo_ui::{ActiveTheme, Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{Screen, Workspace};

/// There while a board is being captured, for the little that is not the same as in a real window.
pub struct Drawing;

impl Global for Drawing {}

pub struct Board {
	/// The name of its drawing.
	pub name: &'static str,
	pub size: (f32, f32),
	pub appearance: Appearance,
	/// Leaves the window as it is in the drawing. It runs once what it opens has arrived.
	pub set: fn(&Entity<Workspace>, &mut Window, &mut App),
}

const WINDOW: (f32, f32) = (1440., 900.);

/// Every screen that is built. A part of the app adds its list here.
pub fn all() -> Vec<Board> {
	[task(), backgrounds()].into_iter().flatten().collect()
}

fn board(name: &'static str, set: fn(&Entity<Workspace>, &mut Window, &mut App)) -> Board {
	Board {
		name,
		size: WINDOW,
		appearance: Appearance::Dark,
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

fn backgrounds() -> Vec<Board> {
	vec![
		board("Fondo", |workspace, _, cx| {
			choose_background(workspace, "rowing", cx);
			open(workspace, Screen::Home, cx);
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| state.show_background_menu(true, cx));
		}),
		board("FondoTodos", |workspace, _, cx| {
			choose_background(workspace, "rowing", cx);
			open(workspace, Screen::Backgrounds, cx);
		}),
		board("FondoEntero", |workspace, _, cx| {
			choose_background(workspace, "paestum", cx);
			open(workspace, Screen::Home, cx);
		}),
		board("FondoDeporte", |workspace, _, cx| {
			choose_background(workspace, "footrace", cx);
			open(workspace, Screen::Home, cx);
		}),
		board("FondoFrase", |workspace, _, cx| {
			choose_background(workspace, "horace", cx);
			open(workspace, Screen::Home, cx);
		}),
		board("FondoDibujo", |workspace, _, cx| {
			choose_background(workspace, "paestum", cx);
			let screen = workspace.read(cx).task(sample::PDF);
			if let Some(screen) = screen {
				screen.update(cx, |screen, cx| screen.set_panel_open(false, cx));
			}
		}),
		board("FondoCodigo", |workspace, _, cx| {
			choose_background(workspace, "paestum", cx);
		}),
	]
}

fn open(workspace: &Entity<Workspace>, screen: Screen, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| state.open(screen, cx));
}

/// The settings a board changes arrive whole, so they say again what the window already was.
fn choose_background(workspace: &Entity<Workspace>, id: &str, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	let dark = cx.theme().is_dark;
	state.update(cx, |state, _| {
		state.change_settings(|settings| {
			settings.language = astreo_engine::Language::Es;
			settings.appearance = if dark {
				astreo_engine::Appearance::Dark
			} else {
				astreo_engine::Appearance::Light
			};
			settings.background = astreo_engine::Background::Picture(id.into());
		});
	});
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
