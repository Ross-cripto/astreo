//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::{cell::Cell, sync::Arc, time::SystemTime};

use astreo_engine::{
	AgentRequest, Command, Data, Desk, ProjectId, Update,
	agent::{Doing, Now, Trouble},
	sample,
	web::{Run, Web, WebStage, WebTrouble},
};
use astreo_ui::{Appearance, ShownHint};
use gpui::{App, AppContext, Entity, Focusable, Global, Window};
use jiff::civil::{Date, date};

use crate::{
	Changed, Screen, Workspace,
	screens::{
		bots::market::MarketScreen,
		project::code::{CodeScreen, FileView},
		task::Preview,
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
	/// The day it is in the drawing, when it says one.
	pub day: Option<Date>,
	/// Leaves the window as it is in the drawing. It runs once what it opens has arrived.
	pub set: fn(&Entity<Workspace>, &mut Window, &mut App),
}

const WINDOW: (f32, f32) = (1440., 900.);

/// Every screen that is built. A part of the app adds its list here.
pub fn all() -> Vec<Board> {
	[
		task(),
		agents(),
		board_screens(),
		project(),
		code(),
		browser(),
	]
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
		day: None,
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

fn browser() -> Vec<Board> {
	fn with(now: SystemTime, web: Web) -> Data {
		let mut data = sample::data(now);
		data.webs.insert(sample::PDF, web);
		data
	}
	fn show(
		workspace: &Entity<Workspace>,
		window: &mut Window,
		cx: &mut App,
	) -> Option<Entity<Preview>> {
		let screen = workspace.read(cx).task(sample::PDF)?;
		let panel = screen.read(cx).panel().clone();
		Some(panel.update(cx, |panel, cx| panel.show_preview(window, cx)))
	}
	fn point(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
		let Some(preview) = show(workspace, window, cx) else {
			return;
		};
		// Its page comes from the engine.
		let done = Cell::new(false);
		window
			.observe(&preview, cx, move |preview, window, cx| {
				let Some(page) = preview.read(cx).page().cloned() else {
					return;
				};
				if !done.replace(true) {
					page.update(cx, |page, cx| {
						let text = "Bájalo al final de la receta, después de los pasos.";
						page.show_pointed(sample::pointed(), text, window, cx);
					});
				}
			})
			.detach();
	}
	let web = |name, data| Board {
		data,
		..board(name, |workspace, window, cx| {
			show(workspace, window, cx);
		})
	};
	let pointing = |name, appearance| Board {
		data: |now| with(now, sample::web()),
		appearance,
		..board(name, point)
	};
	vec![
		pointing("Probar", Appearance::Dark),
		// These have no drawing.
		pointing("ProbarClaro", Appearance::Light),
		web("WebApagada", |now| with(now, sample::web_at(WebStage::Off))),
		web("WebEnciende", |now| {
			let run = Run::read("npm run dev").unwrap_or_default();
			let said = "vite v8.1.0 building client environment for production…".into();
			with(now, sample::web_at(WebStage::Starting { run, said }))
		}),
		web("WebRota", |now| {
			let said = [
				"> recetario@1.4.0 dev",
				"> vite",
				"",
				"error when starting dev server:",
				"Error: Cannot find module './plugins/pdf'",
				"Require stack:",
				"- vite.config.ts",
			];
			let said = said.map(String::from).to_vec();
			with(
				now,
				sample::web_at(WebStage::Failed(WebTrouble::Ended { said })),
			)
		}),
		web("WebSinNavegador", |now| {
			with(now, sample::web_at(WebStage::Failed(WebTrouble::NoBrowser)))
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
		let task = Screen::Task(sample::PDF);
		if state.exists(task) {
			state.open(task, cx);
		}
	});
}
