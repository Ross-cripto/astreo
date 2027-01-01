//! Where a task starts, a project that is added, and the sidebar in each of its states.

use std::{sync::Arc, time::Duration};

use astreo_engine::{Bases, Data, Engine, Update, World, sample};
use astreo_ui::{ActiveTheme, ShownHint, TextExt};
use gpui::{AnyView, App, AppContext, Context, Div, Entity, Render, Window, div, prelude::*, px};

use super::{Board, board};
use crate::{
	AppState, ProjectPage, Screen, Workspace,
	screens::{
		adding::{Adding, AddingScreen, Did, Piece, Said},
		project::tasks::ProjectTasksScreen,
	},
	sidebar::{Filter, Sidebar},
};

pub fn boards() -> Vec<Board> {
	vec![
		board("Fondo", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| state.open(Screen::Home, cx));
		}),
		board("VacioInicio", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				let world = sample::first_day(state.now);
				state.apply(Update::World(Arc::new(world)), cx);
			});
		}),
		board("VacioProyecto", empty_project),
		board("Anadir", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				let world = sample::others_added(state.now);
				state.apply(Update::World(Arc::new(world)), cx);
				state.adding = Some(Arc::new(others()));
				state.open(Screen::AddProject, cx);
			});
		}),
		Board {
			size: (760., 560.),
			..board("AnadirPropio", |workspace, window, cx| {
				let state = workspace.read(cx).state().clone();
				state.update(cx, |state, cx| {
					let world = sample::empty_project(state.now);
					state.apply(Update::World(Arc::new(world)), cx);
					state.adding = Some(Arc::new(own()));
				});
				window.replace_root(cx, |window, cx| {
					let screen = cx.new(|cx| {
						let mut screen = AddingScreen::new(state, window, cx);
						screen.draw_bare();
						screen
					});
					Stage(vec![("", screen.into())])
				});
			})
		},
		Board {
			size: (1156., 960.),
			..board("Barra", sidebars)
		},
	]
}

fn empty_project(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
	let screen = Screen::Project(sample::ADDED, ProjectPage::Tasks);
	let state = workspace.read(cx).state().clone();
	state.update(cx, |state, cx| {
		let world = sample::empty_project(state.now);
		state.apply(Update::World(Arc::new(world)), cx);
		state.open(screen, cx);
		let bases = Bases {
			default: Some("main".into()),
			checked_out: None,
		};
		state.apply(Update::Bases(sample::ADDED, Ok(bases)), cx);
	});
	// The workspace makes the view once it hears that the screen is another.
	let workspace = workspace.clone();
	window.defer(cx, move |_, cx| {
		let ideas = [
			"Una primera versión, para verla ya",
			"Apuntar un riego con un toque",
			"Avisarme cuando toque regar",
		];
		let tasks = workspace.read(cx).screen::<ProjectTasksScreen>(screen);
		if let Some(tasks) = tasks {
			let empty = tasks.read(cx).empty().clone();
			empty.update(cx, |empty, cx| {
				empty.set_ideas(ideas.map(Into::into).into(), cx);
			});
		}
	});
}

fn text(words: &str) -> Piece {
	Piece::Text(words.into())
}

fn others() -> Adding {
	let did = |what: &str, seconds, command: Option<&str>| Did {
		what: what.into(),
		seconds,
		command: command.map(Into::into),
	};
	Adding {
		about: "Lo que le pidas, en cualquier proyecto".into(),
		model: "Opus 5.6".into(),
		said: vec![
			Said::New,
			Said::Bot(vec![text(
				"¿Qué proyecto añadimos? Cuéntame qué quieres hacer, o pégame el enlace.",
			)]),
			Said::Person(
				"Quiero arreglar un fallo de trazos, la librería de dibujo, y mandárselo".into(),
			),
			Said::Bot(vec![
				text(
					"La he encontrado: [trazos/trazos](https://github.com/trazos/trazos). Es de \
					 otros, así que trabajaré dentro de una caja: su código no ve tus carpetas ni \
					 tus claves.",
				),
				text(
					"Para mandarles el arreglo necesito una copia en tu cuenta de GitHub. ¿La hago?",
				),
			]),
			Said::Person("Sí".into()),
			Said::Bot(vec![
				text("Ya está en la barra."),
				Piece::Steps(vec![
					did(
						"Hizo la copia en tu cuenta",
						4,
						Some("gh repo fork trazos/trazos"),
					),
					did("La bajó al PC, dentro de una caja", 12, None),
					did("Leyó cómo piden ellos los cambios", 5, None),
				]),
				Piece::Project(sample::ADDED),
				text("¿Qué falla? Te abro la tarea."),
			]),
		],
	}
}

fn own() -> Adding {
	Adding {
		about: String::new(),
		model: "Opus 5.6".into(),
		said: vec![
			Said::Bot(vec![text(
				"¿Qué proyecto añadimos? Cuéntame qué quieres hacer, o pégame el enlace.",
			)]),
			Said::Person("Una web para apuntar cuándo riego las plantas".into()),
			Said::Bot(vec![text("¿Es para ti, o es un encargo?")]),
			Said::Person("Para mí".into()),
			Said::Bot(vec![
				text("Hecho. Se queda en el PC hasta que me pidas subirlo."),
				Piece::Project(sample::ADDED),
				text("¿Hago una primera versión, para que la veas?"),
			]),
		],
	}
}

fn sidebars(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
	let now = workspace.read(cx).state().read(cx).now;
	let world = workspace.read(cx).state().read(cx).world.clone();
	let find = |title: &str| world.tasks().find(|task| task.title == title).cloned();
	let (Some(pdf), Some(photos), Some(payment)) = (
		world.task(sample::PDF).cloned(),
		find("Fotos que no cargaban"),
		find("Pago con Bizum"),
	) else {
		return;
	};
	let mut closed = (*pdf).clone();
	closed.title = "Unidades en los ingredientes".into();

	let open = |world: World, screen, cx: &mut App| {
		let told = Arc::new(world.clone());
		let data = Data {
			world,
			..sample::data(now)
		};
		let state = crate::start(Engine::start(data), cx);
		state.update(cx, |state, cx| {
			state.apply(Update::World(told), cx);
			state.set_now(now, cx);
			state.open(screen, cx);
		});
		state
	};
	let plain = || sample::data(now).world;
	let task = |id| Screen::Task(id);
	let all = open(plain(), task(pdf.id), cx);
	let over = open(plain(), task(pdf.id), cx);
	over.update(cx, |state, _| state.closed = Some(Arc::new(closed)));
	let yours = open(plain(), task(payment.id), cx);
	let lost = open(sample::lost(now), task(pdf.id), cx);

	cx.set_global(ShownHint("hovered-task".into()));
	window.replace_root(cx, |window, cx| {
		let mut column =
			|state: Entity<AppState>, set: &dyn Fn(&mut Sidebar, &mut Context<Sidebar>)| {
				let sidebar = cx.new(|cx| {
					let mut sidebar = Sidebar::new(state, window, cx);
					sidebar.draw_bare();
					set(&mut sidebar, cx);
					sidebar
				});
				AnyView::from(sidebar)
			};
		Stage(vec![
			("Todo", column(all, &|_, _| {})),
			(
				"Al pasar por encima de una tarea",
				column(over, &|sidebar, _| {
					sidebar.draw_hovered(photos.id, "o sola, el sábado");
				}),
			),
			(
				"Solo lo que te toca",
				column(yours, &|sidebar, cx| {
					sidebar.set_filter(Filter::YourTurn, cx)
				}),
			),
			(
				"Si el PC deja de responder",
				column(lost, &|sidebar, _| {
					sidebar.draw_silent(now - Duration::from_secs(180));
				}),
			),
		])
	});
}

/// Pieces of the window on their own, each under its name.
struct Stage(Vec<(&'static str, AnyView)>);

impl Render for Stage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let stage = div()
			.size_full()
			.flex()
			.sans()
			.bg(theme.page)
			.text_color(theme.text_1);
		if let [("", alone)] = self.0.as_slice() {
			return stage.child(alone.clone());
		}
		let column = |(name, view): &(&'static str, AnyView)| -> Div {
			div()
				.flex_none()
				.w(px(256.))
				.flex()
				.flex_col()
				.gap(px(8.))
				.child(
					div()
						.pl(px(8.))
						.text_size(px(12.))
						.text_color(theme.text_3)
						.child(*name),
				)
				.child(
					div()
						.relative()
						.flex_1()
						.min_h_0()
						.rounded(px(12.))
						.overflow_hidden()
						.child(view.clone())
						.child(
							div()
								.absolute()
								.inset_0()
								.rounded(px(12.))
								.border_1()
								.border_color(theme.line_1),
						),
				)
		};
		stage
			.gap(px(28.))
			.pt(px(20.))
			.px(px(24.))
			.pb(px(24.))
			.children(self.0.iter().map(column))
	}
}
