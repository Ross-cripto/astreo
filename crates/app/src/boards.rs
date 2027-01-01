//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::time::{Duration, UNIX_EPOCH};

use astreo_engine::{
	BotId,
	sample::{self, BotScene},
};
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{Screen, Workspace, state::Side};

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
	[task(), bots()].into_iter().flatten().collect()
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

fn bots() -> Vec<Board> {
	vec![
		board("Bots", |workspace, _, cx| {
			show_bots(workspace, BotScene::Today, |_| Screen::Today, cx);
		}),
		board("VacioBots", |workspace, _, cx| {
			show_bots(workspace, BotScene::First, |_| Screen::Today, cx);
		}),
	]
}

/// The bots of a drawing, on the morning all of them are about.
fn show_bots(
	workspace: &Entity<Workspace>,
	scene: BotScene,
	screen: fn(BotId) -> Screen,
	cx: &mut App,
) {
	let now = jiff::civil::date(2026, 12, 31).at(9, 40, 0, 0);
	let now = now.to_zoned_datetime(jiff::tz::TimeZone::system());
	let now = now.expect("a morning like any other").timestamp();
	let now = UNIX_EPOCH + Duration::from_secs(now.as_second().unsigned_abs());
	let (data, bot) = sample::bot_scene(scene, now);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.show(data);
		state.set_now(now, cx);
		state.show_side(Side::Bots, cx);
		state.open(screen(bot), cx);
	});
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
