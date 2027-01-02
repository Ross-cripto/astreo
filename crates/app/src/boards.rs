//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

mod home;
mod search;
mod terminals;
mod usage;
mod your_turn;

use std::{cell::Cell, path::Path, sync::Arc, time::SystemTime};

use astreo_engine::{
	AgentRequest, BotId, BotShape, BotState, Called, Command, Data, Desk, ProjectId, Pull, Review,
	Update, Visiting, Welcome,
	agent::{Doing, Now, Trouble},
	limits::{Area, GuardrailId},
	sample::{self, BotScene},
	web::{Run, Web, WebStage, WebTrouble},
};
use astreo_ui::{ActiveTheme, Appearance, ShownHint, TextExt};
use chrono::{Local, NaiveDate, TimeZone};
use gpui::{
	AnyView, App, AppContext, Context, Entity, Focusable, Global, Render, WeakEntity, Window, div,
	prelude::*, px,
};

use crate::{
	Changed, Layer, Screen, SettingsPage, Workspace,
	alerts::Stack,
	screens::{
		bots::{
			chat::{BotScreen, Tab},
			market::MarketScreen,
		},
		project::{
			code::{CodeScreen, FileView},
			harness::{HarnessScreen, Page},
		},
		task::{
			Preview, left,
			panel::{Panel, PanelView},
		},
		welcome::WelcomeScreen,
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
	pub day: Option<NaiveDate>,
	/// Leaves the window as it is in the drawing. It runs once what it opens has arrived.
	pub set: fn(&Entity<Workspace>, &mut Window, &mut App),
}

const WINDOW: (f32, f32) = (1440., 900.);

/// Every screen that is built. A part of the app adds its list here.
pub fn all() -> Vec<Board> {
	[
		task(),
		bots(),
		home::boards(),
		pull_request(),
		agents(),
		board_screens(),
		project(),
		code(),
		harness(),
		backgrounds(),
		browser(),
		review(),
		settings(),
		search::boards(),
		terminals::boards(),
		notices(),
		usage::boards(),
		welcome(),
	]
	.into_iter()
	.flatten()
	.collect()
}

/// The notices are a window of their own, over whatever is on the screen.
fn notices() -> Vec<Board> {
	vec![Board {
		name: "Avisos",
		size: (392., 340.),
		appearance: Appearance::Dark,
		data: sample::data,
		day: None,
		set: |workspace, window, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				let inbox = sample::inbox(state.now);
				state.apply(Update::Inbox(Arc::new(inbox)), cx);
			});
			// What the drawing has behind them, where a screen has the desktop.
			let behind = gpui::rgb(0x09090b).into();
			window.replace_root(cx, |window, cx| {
				Stack::new(state, WeakEntity::new_invalid(), Some(behind), window, cx)
			});
		},
	}]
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

fn with_pull(workspace: &Entity<Workspace>, pull: Pull, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.apply(Update::Pull(sample::PDF, Arc::new(pull)), cx);
	});
}

/// The line of the pull request at each step of its way. None of them has a drawing.
fn pull_request() -> Vec<Board> {
	vec![
		board("PrSubiendo", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::sending(), cx)
		}),
		board("PrSinNombre", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::stopped(), cx)
		}),
		board("PrComprobando", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::waiting(), cx)
		}),
		board("PrFallando", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::failing(), cx)
		}),
		board("PrConCambios", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::changed(), cx)
		}),
		board("PrMezclado", |workspace, _, cx| {
			let now = workspace.read(cx).state().read(cx).now;
			with_pull(workspace, sample::pulls::merged(now), cx)
		}),
		board("PrDeOtros", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::offered(), cx)
		}),
		board("PrDeOtrosCambiado", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::offered_again(), cx)
		}),
		board("PrCerrado", |workspace, _, cx| {
			with_pull(workspace, sample::pulls::closed(), cx)
		}),
	]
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
		// These have no drawing.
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
		board("Revisando", |workspace, _, cx| {
			let who = Called {
				name: "Revisor".into(),
				included: None,
				shape: BotShape::Egg,
				color: 0xe8824a,
				said: Vec::new(),
			};
			let doing = Doing::Running {
				line: "npm test".into(),
			};
			with_desk(
				workspace,
				Desk {
					visit: Some(Visiting { who, doing }),
					..Desk::default()
				},
				cx,
			);
		}),
		board("RevisionAMedias", |workspace, _, cx| {
			with_desk(
				workspace,
				Desk {
					is_half_seen: true,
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
		board("BotSinTareas", |workspace, window, cx| {
			show_scene(workspace, BotScene::Jobless, Screen::Bot, cx);
			on_bot(workspace, window, cx, |bot, _, cx| bot.show(Tab::Jobs, cx));
		}),
		board("BotNuevo", |workspace, _, cx| {
			show_scene(workspace, BotScene::Making, Screen::Bot, cx);
		}),
		board("BotNuevoEmpieza", |workspace, _, cx| {
			show_scene(workspace, BotScene::Making, Screen::Bot, cx);
			cx.set_global(ShownHint(("begins", 0usize).into()));
		}),
	]
}

/// Points at what the drawings do, once the page comes from the engine.
fn point_in(preview: &Entity<Preview>, window: &mut Window, cx: &mut App) {
	let done = Cell::new(false);
	window
		.observe(preview, cx, move |preview, window, cx| {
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
		Some(panel.update(cx, |panel, cx| {
			panel.show(PanelView::Preview, window, cx);
			panel.preview(window, cx)
		}))
	}
	fn point(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
		if let Some(preview) = show(workspace, window, cx) {
			point_in(&preview, window, cx);
		}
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
		board("AjustesDeProyecto", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				let project = state.world.projects[0].id;
				state.open_permissions(project, cx);
			});
		}),
		board("Ajustes", |workspace, _, cx| {
			open_settings(SettingsPage::Permissions, workspace, cx);
		}),
		board("AjustesHarness", |workspace, _, cx| {
			open_settings(SettingsPage::Harness, workspace, cx);
		}),
		board("AjustesClaves", |workspace, _, cx| {
			open_settings(SettingsPage::Secrets, workspace, cx);
		}),
		board("AjustesMemoria", |workspace, _, cx| {
			open_settings(SettingsPage::Memory, workspace, cx);
		}),
		board("AjustesPC", |workspace, _, cx| {
			open_settings(SettingsPage::Computer, workspace, cx);
		}),
		board("AjustesDispositivos", |workspace, _, cx| {
			open_settings(SettingsPage::Devices, workspace, cx);
		}),
	]
}

fn code() -> Vec<Board> {
	// A Thursday: what was done on Monday is of this week.
	const DAY: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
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
		// It has no drawing.
		Board {
			data: sample::makes_agent,
			..board("AgenteNuevo", |workspace, _, cx| {
				show_bots(workspace, Screen::Bot(sample::AYUDANTE), cx)
			})
		},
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
	let now = Local.with_ymd_and_hms(2026, 12, 31, 9, 40, 0).single();
	let now = SystemTime::from(now.expect("a morning like any other"));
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

/// Opens a page of the settings over the task most boards start from.
fn open_settings(page: SettingsPage, workspace: &Entity<Workspace>, cx: &mut App) {
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		state.change_settings(|settings| *settings = astreo_engine::sample::settings());
		state.show_layer(Some(Layer::Settings(page)), cx);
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
				welcome.show(Welcome::Devices, window, cx);
			});
		}),
		board("DispositivoMac", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show_joined(window, cx);
			});
		}),
		board("Tour", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::Tour, window, cx);
			});
		}),
		board("TourAuditoria", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::Tour, window, cx);
				(0..3).for_each(|_| welcome.enter(window, cx));
			});
		}),
		board("TourBots", |workspace, window, cx| {
			welcome_at(workspace, window, cx, |welcome, window, cx| {
				welcome.show(Welcome::Tour, window, cx);
				(0..4).for_each(|_| welcome.enter(window, cx));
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

fn review() -> Vec<Board> {
	vec![
		board("Cambios", |workspace, window, cx| {
			let state = workspace.read(cx).state().clone();
			let changes = state.read(cx).changes(sample::PDF);
			let steps = changes.files.iter().find(|file| file.path == STEPS);
			let review = Review {
				notes: steps
					.and_then(|file| sample::note(file))
					.map(Arc::new)
					.into_iter()
					.collect(),
				..review_at_hand(workspace, cx)
			};
			say_review(workspace, review, cx);
			state.update(cx, |state, cx| {
				if state.sidebar_open {
					state.toggle_sidebar(cx);
				}
			});
			let Some(screen) = workspace.read(cx).task(sample::PDF) else {
				return;
			};
			let panel = screen.read(cx).panel().clone();
			panel.update(cx, |panel, cx| panel.set_expanded(true, cx));
			let view = panel.read(cx).changes().clone();
			view.update(cx, |view, cx| {
				view.show(STEPS, cx);
				view.point_at(STEPS, 13, cx);
			});
			view.focus_handle(cx).focus(window, cx);
		}),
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

/// The file that has a note in the drawings.
const STEPS: &str = "src/receta/Pasos.tsx";

fn show_audit(workspace: &Entity<Workspace>, cx: &mut App) -> Option<Entity<Panel>> {
	let screen = workspace.read(cx).task(sample::PDF)?;
	let panel = screen.read(cx).panel().clone();
	panel.update(cx, |panel, cx| panel.look_at(PanelView::Audit, cx));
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
	left::open_first(sample::PDF, cx);
	let state = workspace.read(cx).state().clone();
	cx.update_entity(&state, |state, cx| {
		let task = Screen::Task(sample::PDF);
		if state.exists(task) {
			state.open(task, cx);
		}
		// Every composer is drawn with it, while General has the roles of the first day. The engine is
		// not told, because with its settings come another language and another appearance.
		Arc::make_mut(&mut state.settings).roles.writes.model = Some("opus".into());
	});
}

#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::{
		collections::{BTreeSet, HashMap},
		sync::{
			Mutex,
			atomic::{AtomicUsize, Ordering},
		},
		time::Duration,
	};

	use astreo_engine::Engine;
	use gpui::TestAppContext;
	use serde_json::Value;

	use super::*;

	/// What a screen reader is told of a board: each thing of the window, by its name in the tree.
	fn told(board: &Board) -> HashMap<String, Value> {
		let mut app = TestAppContext::single();
		app.executor().allow_parking();
		let day = board
			.day
			.or(NaiveDate::from_ymd_opt(2026, 12, 31))
			.expect("a day");
		let now = day.and_hms_opt(11, 0, 0).expect("an hour");
		let now = SystemTime::from(now.and_local_timezone(Local).single().expect("a morning"));
		let state = app.update(|cx| {
			crate::prepare(cx);
			cx.set_reduce_motion(true);
			cx.set_global(Drawing);
			let state = crate::start(Engine::start((board.data)(now)), cx);
			state.update(cx, |state, cx| state.set_now(now, cx));
			state
		});
		let (workspace, cx) = app.add_window_view(|window, cx| Workspace::new(state, window, cx));
		let settle = |cx: &mut gpui::VisualTestContext| {
			for _ in 0..10 {
				cx.run_until_parked();
				std::thread::sleep(Duration::from_millis(5));
			}
			cx.run_until_parked();
		};
		settle(cx);
		cx.update(|_, cx| open_sample_task(&workspace, cx));
		settle(cx);
		cx.update(|window, cx| (board.set)(&workspace, window, cx));
		cx.simulate_accessibility_activation();
		settle(cx);
		let tree = cx.update(|window, _| window.debug_a11y_tree_json());
		let mut tree: Value = serde_json::from_str(&tree.expect("there is a tree")).expect("JSON");
		let nodes = tree["nodes"].take();
		let Value::Object(nodes) = nodes else {
			panic!("nothing is told of {}", board.name);
		};
		nodes.into_iter().collect()
	}

	/// What the systems call a control by: its own name, or for some of them what is inside.
	fn is_named(node: &Value, all: &HashMap<String, Value>) -> bool {
		const BY_WHAT_IS_INSIDE: [&str; 8] = [
			"Button",
			"CheckBox",
			"DefaultButton",
			"Link",
			"MenuItem",
			"MenuItemCheckBox",
			"MenuItemRadio",
			"RadioButton",
		];
		fn says_something(node: &Value, all: &HashMap<String, Value>) -> bool {
			let said = [&node["aria"]["label"], &node["aria"]["value"]];
			let inside = node["children"].as_array().into_iter().flatten();
			said.iter()
				.any(|said| said.as_str().is_some_and(|said| !said.trim().is_empty()))
				|| inside
					.filter_map(|id| all.get(id.as_str()?))
					.any(|node| says_something(node, all))
		}
		let role = node["aria"]["role"].as_str().expect("a role");
		let label = node["aria"]["label"].as_str().unwrap_or_default();
		!label.trim().is_empty() || BY_WHAT_IS_INSIDE.contains(&role) && says_something(node, all)
	}

	#[test]
	fn every_control_has_a_name() {
		let boards = all();
		let (next, nameless) = (AtomicUsize::new(0), Mutex::new(BTreeSet::new()));
		let look = || {
			while let Some(board) = boards.get(next.fetch_add(1, Ordering::Relaxed)) {
				let nodes = told(board);
				for node in nodes.values() {
					let (aria, place) = (&node["aria"], &node["source_location"]);
					// A group only stops the clicks that are not for what is behind.
					let is_control = aria["on_action"].is_array() && aria["role"] != "Group";
					if is_control && !is_named(node, &nodes) {
						let said = format!("{} of {place}, as in {}", aria["role"], board.name);
						nameless.lock().unwrap().insert(said);
					}
				}
			}
		};
		std::thread::scope(|scope| {
			for _ in 0..6 {
				scope.spawn(look);
			}
		});
		let nameless = nameless.into_inner().unwrap();
		assert!(nameless.is_empty(), "{nameless:#?}");
	}
}
