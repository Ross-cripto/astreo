//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use astreo_engine::sample;
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{Layer, Screen, SettingsPage, Workspace};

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
	[task(), settings()].into_iter().flatten().collect()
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

fn settings() -> Vec<Board> {
	vec![
		board("AjustesGeneral", |workspace, _, cx| {
			open_settings(SettingsPage::General, workspace, cx);
		}),
		board("AjustesAspecto", |workspace, _, cx| {
			open_settings(SettingsPage::Look, workspace, cx);
		}),
		board("AjustesAvisos", |workspace, _, cx| {
			open_settings(SettingsPage::Notices, workspace, cx);
		}),
		board("AjustesAtajos", |workspace, _, cx| {
			open_settings(SettingsPage::Keys, workspace, cx);
		}),
		board("AjustesPC", |workspace, _, cx| {
			open_settings(SettingsPage::Computer, workspace, cx);
		}),
		board("AjustesDispositivos", |workspace, _, cx| {
			open_settings(SettingsPage::Devices, workspace, cx);
		}),
	]
}

/// Opens a page of the settings over the task most boards start from.
fn open_settings(page: SettingsPage, workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.change_settings(|settings| *settings = astreo_engine::sample::settings());
		state.show_layer(Some(Layer::Settings(page)), cx);
	});
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
