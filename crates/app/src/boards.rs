//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use astreo_engine::{
	AgentRequest, Command, Data, Desk, Update, Welcome,
	agent::{Doing, Now, Trouble},
	sample,
};
use std::{sync::Arc, time::SystemTime};

use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Context, Entity, Global, Window};

use crate::{
	Changed, Screen, Workspace,
	screens::{bots::market::MarketScreen, welcome::WelcomeScreen},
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
	[task(), agents(), board_screens(), project(), welcome()]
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
	set: fn(&mut MarketScreen, &mut Context<MarketScreen>),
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
	cx.update_entity(&state, |state, cx| state.open(screen, cx));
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
