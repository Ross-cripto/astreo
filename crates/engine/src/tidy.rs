use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use crate::{TaskState, engine::State};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl State {
	/// Takes out of the list the tasks that ended long enough ago. It stays quiet: it is not
	/// something the person did just now and may want back.
	pub(crate) fn close_finished(&mut self, now: SystemTime) {
		if self.store.is_none() {
			return;
		}
		let keep = DAY * self.settings.close_after_days;
		let mut closed = false;
		for project in &mut self.data.world.projects {
			let old = |task: &crate::Task| {
				task.state == TaskState::Done
					&& now
						.duration_since(task.changed_at)
						.is_ok_and(|passed| passed >= keep)
			};
			if project.tasks.iter().any(|task| old(task)) {
				Arc::make_mut(project).tasks.retain(|task| !old(task));
				closed = true;
			}
		}
		if closed {
			self.tell_world();
		}
	}
}

#[cfg(test)]
mod tests {
	use async_channel::Receiver;

	use super::*;
	use crate::{Agent, Command, Engine, Opens, Place, Settings, Update, World, engine::Message};

	fn world(updates: &Receiver<Update>, is_it: impl Fn(&World) -> bool) -> Arc<World> {
		loop {
			match updates.recv_blocking().unwrap() {
				Update::World(world) if is_it(&world) => return world,
				_ => {}
			}
		}
	}

	#[test]
	fn a_finished_task_leaves_the_list_after_its_days_and_not_before() {
		let folder = tempfile::tempdir().unwrap();
		let (engine, updates) = Engine::open(&folder.path().join("astreo.db")).unwrap();
		let path = folder.path().to_owned();
		engine.send(Command::AddProject { path });
		let project = world(&updates, |world| !world.projects.is_empty()).projects[0].id;
		for title in ["old", "recent", "open"] {
			engine.send(Command::NewTask {
				project,
				title: title.into(),
				agent: Agent::Claude,
			});
		}
		world(&updates, |world| world.tasks().count() == 3);
		let end = Message::Apply(Box::new(|state| {
			let tasks = [("old", 4, true), ("recent", 2, true), ("open", 9, false)];
			for (title, days, done) in tasks {
				let found = state.data.world.tasks().find(|task| task.title == title);
				let id = found.unwrap().id;
				state.change_task(id, |task| {
					task.changed_at = SystemTime::now() - DAY * days;
					if done {
						task.state = TaskState::Done;
					}
				});
			}
			state.close_finished(SystemTime::now());
		}));
		engine.inbox.try_send(end).unwrap();
		let left = world(&updates, |world| world.tasks().count() == 2);
		assert!(left.tasks().all(|task| task.title != "old"));

		// Changing the days counts at once.
		engine.send(Command::SetSettings(Settings {
			close_after_days: 1,
			..Settings::default()
		}));
		let left = world(&updates, |world| world.tasks().count() == 1);
		assert_eq!(left.tasks().next().unwrap().title, "open");
	}

	#[test]
	fn opens_where_the_person_was_if_they_want_to() {
		let folder = tempfile::tempdir().unwrap();
		let database = folder.path().join("astreo.db");
		let opened = |change: &dyn Fn(&Engine)| {
			let (engine, updates) = Engine::open(&database).unwrap();
			change(&engine);
			drop(engine);
			let mut place = None;
			while let Ok(update) = updates.recv_blocking() {
				if let Update::Place(told) = update {
					place = Some(told);
				}
			}
			place
		};
		let go = |engine: &Engine| engine.send(Command::RememberPlace(Place::Board));
		assert_eq!(opened(&go), None);
		assert_eq!(opened(&|_| {}), Some(Place::Board));
		let home = Settings {
			opens: Opens::Home,
			..Settings::default()
		};
		opened(&|engine| engine.send(Command::SetSettings(home.clone())));
		assert_eq!(opened(&|_| {}), None);
	}
}
