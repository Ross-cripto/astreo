//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::{path::Path, sync::Arc};

use astreo_engine::{Review, Update, sample};
use astreo_ui::{ActiveTheme, Appearance, ShownHint, TextExt};
use gpui::{
	AnyView, App, AppContext, Context, Entity, Global, Render, Window, div, prelude::*, px,
};

use crate::{Screen, Workspace, screens::task::{Panel, PanelView}};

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
	[task(), review()].into_iter().flatten().collect()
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

fn review() -> Vec<Board> {
	vec![
		board("Auditoria", |workspace, _, cx| {
			show_audit(workspace, cx);
			cx.set_global(ShownHint(
				("panel-view", PanelView::Preview as usize).into(),
			));
		}),
		Board {
			size: (664., 960.),
			..board("AuditoriaAbierta", |workspace, window, cx| {
				let review = review_at_hand(workspace, cx);
				say_review(workspace, review, cx);
				let Some(panel) = show_audit(workspace, cx) else {
					return;
				};
				let view = panel.read(cx).audit().clone();
				view.update(cx, |view, cx| view.open_all(cx));
				window.replace_root(cx, |_, _| Alone(panel.into()));
			})
		},
	]
}

fn show_audit(workspace: &Entity<Workspace>, cx: &mut App) -> Option<Entity<Panel>> {
	let screen = workspace.read(cx).task(sample::PDF)?;
	let panel = screen.read(cx).panel().clone();
	panel.update(cx, |panel, cx| panel.show(PanelView::Audit, cx));
	Some(panel)
}

/// What the engine says of a task while its copy is at hand.
fn review_at_hand(workspace: &Entity<Workspace>, cx: &mut App) -> Review {
	let state = workspace.read(cx).state().clone();
	let review = state.read(cx).review(sample::PDF);
	Review {
		copy: Some(Path::new("/").into()),
		..(*review).clone()
	}
}

fn say_review(workspace: &Entity<Workspace>, review: Review, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.apply(Update::Review(sample::PDF, Arc::new(review)), cx);
	});
}

/// A piece of a screen with room around it.
struct Alone(AnyView);

impl Render for Alone {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		div()
			.size_full()
			.p(px(20.))
			.bg(theme.page)
			.text_color(theme.text_1)
			.sans()
			.line_height(px(18.))
			.child(self.0.clone())
	}
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
