//! What there is to see of a computer that does not answer. The last it told stays, but nothing of it
//! is known to be at work: it is all shown paused until it says again.

use astreo_engine::{BotState, TaskState, World};

pub(crate) fn paused(world: &World) -> World {
	let mut world = world.clone();
	for project in &mut world.projects {
		for task in &mut std::sync::Arc::make_mut(project).tasks {
			if matches!(task.state, TaskState::Working { .. }) {
				std::sync::Arc::make_mut(task).state = TaskState::Paused;
			}
		}
	}
	for bot in &mut world.bots {
		std::sync::Arc::make_mut(bot).state = BotState::Paused;
	}
	world
}

#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::time::SystemTime;

	use astreo_engine::{
		Engine, Update,
		link::{Connection, There},
		sample,
	};
	use gpui::{AppContext, TestAppContext};

	use super::*;
	use crate::AppState;

	#[gpui::test]
	fn what_a_silent_computer_told_is_paused_until_it_is_back(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		let (engine, _) = Engine::start(sample::data(SystemTime::now()));
		let state = cx.new(|cx| AppState::new(engine, cx));
		let world = sample::data(SystemTime::now()).world;
		let works = |world: &World| {
			world
				.tasks()
				.filter(|task| matches!(task.state, TaskState::Working { .. }))
				.count()
		};
		let at_work = works(&world);
		assert!(at_work > 0);
		state.update(cx, |state, cx| {
			state.apply(Update::World(world.into()), cx);
			state.draw_lost("PC", SystemTime::UNIX_EPOCH, cx);
			assert_eq!(works(&state.world), 0);
			assert!(
				state
					.world
					.bots
					.iter()
					.all(|bot| bot.state == BotState::Paused)
			);
			let back = There {
				name: "PC".into(),
				connection: Connection::On,
				here: false,
			};
			state.apply(Update::There(back.into()), cx);
			assert_eq!(works(&state.world), at_work);
		});
	}
}
