use serde::{Deserialize, Serialize};

use crate::{BotId, DeviceId, Opens, ProjectId, TaskId, Update, engine::State, store::StoreError};

/// Where the person is in the window, to come back to it the next time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
	#[default]
	Home,
	Task(TaskId),
	Tasks,
	Board,
	Project(ProjectId),
	Today,
	Agents,
	Market,
	Bot(BotId),
}

const KEY: &str = "last_place";

impl State {
	pub(crate) fn remember_place(&mut self, place: Place) {
		let Some(store) = &self.store else {
			return;
		};
		let value = serde_json::to_string(&place).expect("a place is plain data");
		let key = self.place_key();
		let kept = store.db().execute(
			"INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
			(key, value),
		);
		if let Err(error) = kept {
			self.tell(Update::Failed(StoreError::from(error).into()));
		}
	}

	/// Each device opens where the person was in it.
	fn place_key(&self) -> String {
		match self.asking_device(self.clients.asker()) {
			Some(DeviceId(device)) => format!("{KEY}_{device}"),
			None => KEY.to_owned(),
		}
	}

	/// Told once, when Astreo opens, after the world that says whether the place is still there.
	pub(crate) fn tell_place(&self) {
		if self.settings.opens != Opens::LastPlace {
			return;
		}
		let Some(store) = &self.store else {
			return;
		};
		let kept: Option<String> = store
			.db()
			.query_row(
				"SELECT value FROM settings WHERE key = ?1",
				[self.place_key()],
				|row| row.get(0),
			)
			.ok();
		if let Some(place) = kept.and_then(|kept| serde_json::from_str(&kept).ok()) {
			self.tell(Update::Place(place));
		}
	}
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use super::*;
	use crate::{Command, Engine, Settings};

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
		opened(&|engine| {
			engine.send(Command::ChangeSettings {
				was: Arc::default(),
				to: home.clone(),
			})
		});
		assert_eq!(opened(&|_| {}), None);
	}
}
