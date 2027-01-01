//! The screens of the design, set up with the sample so they can be compared with their drawings:
//!
//! ```sh
//! cargo run -p astreo --features sample --example capture -- Main
//! ```
//!
//! Each drawing is `design/<name>.png`, at twice its size.

use std::path::Path;

use astreo_engine::{
	AgentRequest, Command, Data, Desk, Review, Update,
	agent::{Doing, Now, Trouble},
	sample,
};
use std::{sync::Arc, time::SystemTime};

use astreo_ui::{ActiveTheme, Appearance, ShownHint, TextExt};
use gpui::{
	AnyView, App, AppContext, Context, Entity, Focusable, Global, Render, Window, div, prelude::*,
	px,
};

use crate::{
	Changed, Screen, Workspace,
	screens::bots::market::MarketScreen,
	screens::task::{Panel, PanelView},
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
	[task(), agents(), board_screens(), project(), review()]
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
		let task = Screen::Task(sample::PDF);
		if state.exists(task) {
			state.open(task, cx);
		}
	});
}
