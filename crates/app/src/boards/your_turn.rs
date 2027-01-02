//! «Your turn» with nothing in it, as the drawing of the empty lists has it under the search.

use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{Agent, Data, Engine, TaskId, TaskState, Update, sample};
use gpui::{AnyView, App, AppContext, Window};

use crate::sidebar::{Filter, Sidebar};

pub(super) fn section(now: SystemTime, window: &mut Window, cx: &mut App) -> AnyView {
	let mut world = sample::data(now).world;
	world.bots.clear();
	world.projects.truncate(1);
	let project = Arc::make_mut(&mut world.projects[0]);
	let like = project.tasks[0].clone();
	let works = |id, title: &str, agent, doing: &str, minutes: u64| {
		let mut task = (*like).clone();
		task.id = TaskId(id);
		task.title = title.into();
		task.agent = agent;
		task.state = TaskState::Working {
			doing: doing.into(),
		};
		task.changed_at = now - Duration::from_secs(60 * minutes);
		Arc::new(task)
	};
	project.tasks = vec![
		works(
			201,
			"Buscar por ingrediente",
			Agent::Claude,
			"Escribiendo las pruebas",
			12,
		),
		works(
			202,
			"Quitar el carrito viejo",
			Agent::Codex,
			"Buscando quién lo usa",
			4,
		),
	];
	let data = Data {
		world: world.clone(),
		..sample::data(now)
	};
	let state = crate::start(Engine::start(data), cx);
	state.update(cx, |state, cx| {
		state.apply(Update::World(Arc::new(world)), cx);
		state.set_now(now, cx);
	});
	let sidebar = cx.new(|cx| {
		let mut sidebar = Sidebar::new(state, window, cx);
		sidebar.draw_section();
		sidebar.set_filter(Filter::YourTurn, cx);
		sidebar
	});
	sidebar.into()
}
