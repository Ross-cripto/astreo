//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use astreo_engine::{
	AgentRequest, BotState, Command, Data, Desk, Update,
	agent::{Doing, Now, Trouble},
	limits::{Area, GuardrailId},
	sample,
};
use std::{sync::Arc, time::SystemTime};

use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{
	Changed, Screen, Workspace,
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
	/// What there is in the app, at the time of the drawing.
	pub data: fn(SystemTime) -> Data,
	/// Leaves the window as it is in the drawing. It runs once what it opens has arrived.
	pub set: fn(&Entity<Workspace>, &mut Window, &mut App),
}

const WINDOW: (f32, f32) = (1440., 900.);

/// Every screen that is built. A part of the app adds its list here.
pub fn all() -> Vec<Board> {
	[task(), agents(), board_screens(), project(), harness()]
		.into_iter()
		.flatten()
		.collect()
}

fn board(name: &'static str, set: fn(&Entity<Workspace>, &mut Window, &mut App)) -> Board {
	Board {
		name,
		size: WINDOW,
		appearance: Appearance::Dark,
		data: sample::data,
		set,
	}
}

/// Its agent is as said, which the sample never is.
fn with_desk(workspace: &Entity<Workspace>, desk: Desk, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.apply(Update::Desk(sample::PDF, Arc::new(desk)), cx);
	});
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
		// These two have no drawing.
		board("SinSesion", |workspace, _, cx| {
			let trouble = Some(Trouble::SignedOut);
			let now = Now::Gone { trouble };
			with_desk(
				workspace,
				Desk {
					now,
					..Desk::default()
				},
				cx,
			);
		}),
		board("Trabajando", |workspace, _, cx| {
			let now = Now::Working {
				doing: Doing::Writing,
				step: None,
			};
			with_desk(
				workspace,
				Desk {
					now,
					..Desk::default()
				},
				cx,
			);
			cx.set_global(ShownHint("stop".into()));
		}),
	]
}

fn project() -> Vec<Board> {
	fn show(page: ProjectPage, workspace: &Entity<Workspace>, cx: &mut App) {
		open(workspace, Screen::Project(sample::RECETARIO, page), cx);
	}
	vec![
		board("Proyecto", |workspace, _, cx| {
			show(ProjectPage::Summary, workspace, cx);
		}),
		board("BarraA", |workspace, _, cx| {
			show(ProjectPage::Summary, workspace, cx);
			cx.set_global(ShownHint(
				("project-page", ProjectPage::Tasks as usize).into(),
			));
		}),
		board("ProyectoTareas", |workspace, _, cx| {
			show(ProjectPage::Tasks, workspace, cx);
		}),
		Board {
			data: sample::new_project,
			..board("VacioResumen", |workspace, _, cx| {
				show(ProjectPage::Summary, workspace, cx);
			})
		},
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

fn board_screens() -> Vec<Board> {
	vec![
		board("Tablero", |workspace, _, cx| {
			open(workspace, Screen::Board, cx);
		}),
		board("VacioTablero", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			let (world, empty) = sample::empty_board(state.read(cx).now);
			let (world, empty) = (Arc::new(world), Arc::new(empty));
			// The engine still tells the board of its sample, which is not the one in this drawing.
			cx.subscribe(&state, move |state, event, cx| {
				if *event == Changed::Board && state.read(cx).board != empty {
					let (world, empty) = (world.clone(), empty.clone());
					state.update(cx, |state, cx| {
						state.apply(Update::World(world), cx);
						state.apply(Update::Board(empty), cx);
					});
				}
			})
			.detach();
			cx.update_entity(&state, |state, cx| state.open(Screen::Board, cx));
		}),
		board("Varias", |workspace, _, cx| {
			open(workspace, Screen::Tasks, cx);
		}),
	]
}

fn open(workspace: &Entity<Workspace>, screen: Screen, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| state.open(screen, cx));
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
		let task = Screen::Task(sample::PDF);
		if state.exists(task) {
			state.open(task, cx);
		}
	});
}
