//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use astreo_engine::{Update, Welcome, sample};
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Context, Entity, Global, Window};

use crate::{Screen, Workspace, screens::welcome::WelcomeScreen};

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
	[task(), welcome()].into_iter().flatten().collect()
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

fn welcome() -> Vec<Board> {
	vec![
		board("Intro", |workspace, _, cx| {
			open(workspace, Screen::Welcome, cx)
		}),
		board("Instalar", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::Writers, window, cx);
			});
		}),
		board("Permiso", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::OwnAgents, window, cx);
			});
		}),
		board("Dispositivos", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show_devices(false, window, cx);
			});
		}),
		board("DispositivoMac", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show_devices(true, window, cx);
			});
		}),
		board("Tour", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::Tour, window, cx);
			});
		}),
	]
}

fn welcome_at(
	workspace: &Entity<Workspace>,
	window: &mut Window,
	cx: &mut App,
	show: fn(&mut WelcomeScreen, &mut Window, &mut Context<WelcomeScreen>),
) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.apply(Update::Writers(sample::writers().into()), cx);
	});
	open(workspace, Screen::Welcome, cx);
	// The screen is made once what was just said is heard.
	let workspace = workspace.clone();
	window.defer(cx, move |window, cx| {
		if let Some(welcome) = workspace.read(cx).welcome() {
			welcome.update(cx, |welcome, cx| show(welcome, window, cx));
		}
	});
}

fn open(workspace: &Entity<Workspace>, screen: Screen, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| state.open(screen, cx));
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
