//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::sync::Arc;

use astreo_engine::{
	AgentRequest, BotState, Command, Update,
	limits::{Area, GuardrailId},
	sample,
};
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{
	Screen, Workspace,
	screens::{
		bots::market::MarketScreen,
		project::harness::{HarnessScreen, Page},
	},
	state::{MarketPage, ProjectPage, Side},
};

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
	[task(), agents(), harness()]
		.into_iter()
		.flatten()
		.collect()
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

fn agents() -> Vec<Board> {
	vec![
		board("AjustesAgentes", |workspace, _, cx| {
			show_bots(workspace, Screen::Agents, cx)
		}),
		board("VacioAgentes", |workspace, _, cx| {
			show_bots(workspace, Screen::Agents, cx);
			let state = workspace.read(cx).state().clone();
			let empty = Box::new(sample::agents::newcomer());
			state
				.read(cx)
				.send(Command::Agents(AgentRequest::Show(empty)));
		}),
		board("Mercado", |workspace, _, cx| {
			show_bots(workspace, Screen::Market(MarketPage::Front), cx)
		}),
		board("MercadoLupa", |workspace, _, cx| {
			show_bots(workspace, Screen::Market(MarketPage::Front), cx);
			on_market(workspace, cx, |market, cx| market.open_listing("lupa", cx));
		}),
		board("MercadoPC", |workspace, _, cx| {
			show_bots(workspace, Screen::Market(MarketPage::Yours), cx);
			on_market(workspace, cx, |market, cx| market.expand("caza-copias", cx));
		}),
	]
}

fn show_bots(workspace: &Entity<Workspace>, screen: Screen, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.show_side(Side::Bots, cx);
		state.open(screen, cx);
	});
}

/// Once the market is on screen.
fn on_market(
	workspace: &Entity<Workspace>,
	cx: &mut App,
	set: fn(&mut MarketScreen, &mut gpui::Context<MarketScreen>),
) {
	let workspace = workspace.clone();
	let screen = workspace.read(cx).state().read(cx).screen;
	cx.defer(move |cx| {
		if let Some(market) = workspace.read(cx).screen::<MarketScreen>(screen) {
			market.update(cx, set);
		}
	});
}

fn harness() -> Vec<Board> {
	vec![
		board("Harness", |workspace, _, cx| {
			open_harness(workspace, Page::Front, cx);
			ayudante_says(workspace, "¿Pongo 13 como mínimo?", BotState::Waiting, cx);
		}),
		board("HarnessTodos", |workspace, _, cx| {
			open_harness(workspace, Page::All, cx);
			ayudante_says(workspace, "¿Pongo 13 como mínimo?", BotState::Waiting, cx);
		}),
		board("HarnessRegla", |workspace, _, cx| {
			let page = Page::Kind {
				area: Area::Interface,
				from: Some(GuardrailId("colors".into())),
			};
			open_harness(workspace, page, cx);
			ayudante_says(workspace, "Puesto, 13 como mínimo", BotState::Calm, cx);
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				let harnesses = sample::harnesses_after(state.now);
				state.apply(Update::Harnesses(Arc::new(harnesses)), cx);
				let talk = Arc::new(sample::harness_talk_after());
				state.apply(Update::HarnessTalk(sample::RECETARIO, talk), cx);
			});
		}),
	]
}

fn open_harness(workspace: &Entity<Workspace>, page: Page, cx: &mut App) {
	let screen = Screen::Project(sample::RECETARIO, ProjectPage::Harness);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| state.open(screen, cx));
	// The screen is made once the workspace hears that the person went there.
	let workspace = workspace.clone();
	cx.defer(move |cx| {
		if let Some(view) = workspace.read(cx).screen::<HarnessScreen>(screen) {
			view.update(cx, |view, cx| view.go(page, cx));
		}
	});
}

/// The last words of Ayudante, the first of the bots.
fn ayudante_says(workspace: &Entity<Workspace>, last: &str, bot_state: BotState, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		let mut world = (*state.world).clone();
		let mut ayudante = (*world.bots[0]).clone();
		(ayudante.state, ayudante.last) = (bot_state, last.into());
		ayudante.changed_at = state.now;
		world.bots[0] = ayudante.into();
		state.apply(Update::World(Arc::new(world)), cx);
	});
}

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
