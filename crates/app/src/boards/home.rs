//! Where a task starts, a project that is added, and the sidebar in each of its states.

use std::{sync::Arc, time::Duration};

use astreo_engine::{Bases, Data, Engine, Pull, Update, World, sample};
use astreo_ui::{ActiveTheme, ShownHint, TextExt};
use gpui::{AnyView, App, AppContext, Context, Div, Entity, Render, Window, div, prelude::*, px};

use super::{Board, board, search::saturday};
use crate::{
	AppState, ProjectPage, Screen, Workspace,
	screens::{bots::chat::BotScreen, project::tasks::ProjectTasksScreen},
	sidebar::{Filter, Sidebar},
};

pub fn boards() -> Vec<Board> {
	vec![
		board("VacioInicio", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, _| state.show(sample::begins(state.now)));
		}),
		board("VacioProyecto", empty_project),
		board("Anadir", |workspace, _, cx| {
			let state = workspace.read(cx).state().clone();
			state.update(cx, |state, cx| {
				state.show(sample::adds_others(state.now));
				state.open(Screen::Bot(sample::AYUDANTE), cx);
			});
		}),
		Board {
			size: (760., 560.),
			..board("AnadirPropio", |workspace, window, cx| {
				let state = workspace.read(cx).state().clone();
				state.update(cx, |state, cx| {
					state.show(sample::adds_own(state.now));
					state.open(Screen::Bot(sample::AYUDANTE), cx);
				});
				window.replace_root(cx, |window, cx| {
					let screen = cx.new(|cx| {
						let mut screen = BotScreen::new(sample::AYUDANTE, state, window, cx);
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
			..Bases::default()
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

	let open_at = |now, world: World, screen, cx: &mut App| {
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
	let open = |world, screen, cx: &mut App| open_at(now, world, screen, cx);
	let plain = || sample::data(now).world;
	let task = |id| Screen::Task(id);
	let all = open(plain(), task(pdf.id), cx);
	// A Wednesday at the same hour, so that three days later is the Saturday that is drawn.
	let wednesday = saturday(now) - Duration::from_secs(3 * 24 * 60 * 60);
	let over = open_at(wednesday, sample::data(wednesday).world, task(pdf.id), cx);
	over.update(cx, |state, cx| {
		state.closed = Some(Arc::new(closed));
		let merged = Pull {
			closes: Some(wednesday + Duration::from_secs(3 * 24 * 60 * 60)),
			..Pull::default()
		};
		state.apply(Update::Pull(photos.id, Arc::new(merged)), cx);
	});
	let yours = open(plain(), task(payment.id), cx);
	let lost = open(plain(), task(pdf.id), cx);
	lost.update(cx, |state, cx| {
		state.draw_lost("El PC", now - Duration::from_secs(180), cx);
	});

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
					sidebar.draw_hovered(photos.id);
				}),
			),
			(
				"Solo lo que te toca",
				column(yours, &|sidebar, cx| {
					sidebar.set_filter(Filter::YourTurn, cx)
				}),
			),
			("Si el PC deja de responder", column(lost, &|_, _| {})),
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
						.small()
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
