//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::{
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use astreo_engine::{
	AgentRequest, BotId, Command, Desk, Update,
	agent::{Doing, Now, Trouble},
	sample::{self, BotScene},
};

use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Global, Window};

use crate::{
	Changed, Screen, Workspace,
	screens::bots::{
		chat::{BotScreen, Tab},
		market::MarketScreen,
	},
	state::{MarketPage, Side},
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
	[task(), bots(), agents(), board_screens()]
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

fn bots() -> Vec<Board> {
	vec![
		board("Bots", |workspace, _, cx| {
			show_scene(workspace, BotScene::Today, |_| Screen::Today, cx);
		}),
		board("VacioBots", |workspace, _, cx| {
			show_scene(workspace, BotScene::First, |_| Screen::Today, cx);
		}),
		board("Bot", |workspace, window, cx| {
			// This one alone is at the hour of the projects, whose sidebar it has.
			let now = workspace.read(cx).state().read(cx).now;
			show_scene_at(now, workspace, BotScene::Trouble, Screen::Bot, cx);
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| state.show_side(Side::Projects, cx));
			on_bot(workspace, window, cx, |bot, _, cx| {
				bot.talk().update(cx, |talk, cx| talk.toggle((3, 2), cx));
			});
		}),
		board("BotAlLado", |workspace, window, cx| {
			show_scene(workspace, BotScene::Beside, Screen::Bot, cx);
			on_bot(workspace, window, cx, |bot, _, cx| {
				bot.show(Tab::Browser, cx)
			});
		}),
		board("BotCrece", |workspace, window, cx| {
			show_scene(workspace, BotScene::Grows, Screen::Bot, cx);
			on_bot(workspace, window, cx, |bot, _, cx| {
				bot.show(Tab::Profile, cx)
			});
		}),
		board("BotLibre", |workspace, window, cx| {
			show_scene(workspace, BotScene::Free, Screen::Bot, cx);
			on_bot(workspace, window, cx, |bot, _, cx| {
				bot.show(Tab::Profile, cx)
			});
		}),
		board("BotNavegador", |workspace, _, cx| {
			show_scene(workspace, BotScene::Browser, Screen::Bot, cx);
		}),
		board("BotTareas", |workspace, window, cx| {
			show_scene(workspace, BotScene::Jobs, Screen::Bot, cx);
			on_bot(workspace, window, cx, |bot, window, cx| {
				bot.show(Tab::Jobs, cx);
				bot.panel()
					.update(cx, |panel, cx| panel.open_first_job(window, cx));
			});
		}),
		board("BotNuevo", |workspace, _, cx| {
			show_scene(workspace, BotScene::Making, Screen::Bot, cx);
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

/// The bots of a drawing, on the morning all of them are about.
fn show_scene(
	workspace: &Entity<Workspace>,
	scene: BotScene,
	screen: fn(BotId) -> Screen,
	cx: &mut App,
) {
	let now = jiff::civil::date(2026, 12, 31).at(9, 40, 0, 0);
	let now = now.to_zoned_datetime(jiff::tz::TimeZone::system());
	let now = now.expect("a morning like any other").timestamp();
	let now = UNIX_EPOCH + Duration::from_secs(now.as_second().unsigned_abs());
	show_scene_at(now, workspace, scene, screen, cx);
}

fn show_scene_at(
	now: SystemTime,
	workspace: &Entity<Workspace>,
	scene: BotScene,
	screen: fn(BotId) -> Screen,
	cx: &mut App,
) {
	let (data, bot) = sample::bot_scene(scene, now);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.show(data);
		state.set_now(now, cx);
		state.show_side(Side::Bots, cx);
		state.open(screen(bot), cx);
	});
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

/// Does something in the conversation with a bot, which is there from the next frame.
fn on_bot(
	workspace: &Entity<Workspace>,
	window: &mut Window,
	cx: &mut App,
	set: fn(&mut BotScreen, &mut Window, &mut gpui::Context<BotScreen>),
) {
	let workspace = workspace.clone();
	let screen = workspace.read(cx).state().read(cx).screen;
	window.defer(cx, move |window, cx| {
		if let Some(bot) = workspace.read(cx).screen::<BotScreen>(screen) {
			bot.update(cx, |bot, cx| set(bot, window, cx));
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

/// Opens the task most boards start from.
pub fn open_sample_task(workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		state.open(Screen::Task(sample::PDF), cx)
	});
}
