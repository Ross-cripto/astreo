use std::{
	collections::HashMap,
	sync::Arc,
	thread,
	time::{Duration, Instant, SystemTime},
};

use super::{
	AskedKey, Key, KeyCommand, KeyFailure, Memory, Secret, StorageFailure, TaskKeys, Vault,
	computer::Computer,
	key_hosts, key_name,
	records::{self, Own, Row},
};
use crate::{
	Agent, Failure, ProjectId, StoreError, TaskId, Update,
	engine::State,
	project::MissingKey,
	sandbox::{KeyId, StandIn, WallKey, random},
};

/// For how long a key that was taken out can come back, or an agent.
pub(crate) const UNDO: Duration = Duration::from_secs(10);

pub(crate) struct KeyState {
	vault: Arc<dyn Vault>,
	own: HashMap<KeyId, Own>,
	/// Where the last one that was taken out was, and since when it is.
	position: usize,
	removed_at: Option<Instant>,
}

impl KeyState {
	/// With the storage of the system only if something is kept: what is not, leaves nothing there.
	pub(crate) fn new(keeps: bool) -> Self {
		let vault: Arc<dyn Vault> = if keeps && !cfg!(test) {
			Arc::new(Computer)
		} else {
			Arc::new(Memory::default())
		};
		Self {
			vault,
			own: HashMap::new(),
			position: 0,
			removed_at: None,
		}
	}
}

impl State {
	/// Brings the keys from the disk, and deletes the values of those that were on their way out.
	pub(crate) fn load_keys(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let rows = match records::all(store.db()) {
			Ok(rows) => rows,
			Err(error) => return self.tell(Update::Failed(error.into())),
		};
		for Row { key, own, removed } in rows {
			if removed || self.data.world.project(key.project).is_none() {
				self.delete_value(key.id);
			} else {
				self.keys.own.insert(key.id, own);
				self.data.keys.keys.push(key);
			}
		}
	}

	pub(crate) fn tell_keys(&self) {
		self.tell(Update::Keys(Arc::new(self.data.keys.clone())));
	}

	pub(crate) fn key_command(&mut self, command: KeyCommand) {
		let done = match command {
			KeyCommand::Put {
				project,
				name,
				hosts,
				value,
			} => self.put_key(project, &name, &hosts, value),
			KeyCommand::Change { key, hosts, value } => self.change_key(key, &hosts, value),
			KeyCommand::Remove(key) => self.remove_key(key),
			KeyCommand::UndoRemove => self.undo_remove_key(),
			KeyCommand::Refuse { task, name } => {
				let asked = &mut self.data.keys.asked;
				asked.retain(|asked| (asked.task, &asked.name) != (task, &name));
				self.tell_asked();
				Ok(())
			}
		};
		if let Err(failure) = done {
			self.tell(Update::Failed(failure));
		}
	}

	fn in_store(
		&self,
		change: impl FnOnce(&rusqlite::Connection) -> Result<(), StoreError>,
	) -> Result<(), Failure> {
		let done = self.store.as_ref().map(|store| change(store.db()));
		Ok(done.transpose().map(drop)?)
	}

	fn check_name(&self, project: ProjectId, name: &str) -> Result<(), KeyFailure> {
		let same = |key: &Key| key.project == project && key.name == name;
		if self.data.keys.keys.iter().any(same) {
			return Err(KeyFailure::TakenName);
		}
		Ok(())
	}

	fn put_key(
		&mut self,
		project: ProjectId,
		name: &str,
		hosts: &[String],
		value: Secret,
	) -> Result<(), Failure> {
		let Some(of) = self.data.world.project(project) else {
			return Ok(());
		};
		let name = key_name(name)?;
		self.check_name(project, &name)?;
		let label = label(&name, &of.name);
		let no_chance = |error: std::io::Error| StoreError::from(error);
		let key = Key {
			id: KeyId::random().map_err(no_chance)?,
			project,
			name,
			hosts: key_hosts(hosts.iter().map(|host| &**host))?,
			used: None,
		};
		let own = Own {
			seed: random().map_err(no_chance)?,
			version: 0,
		};
		let row = Row {
			key,
			own,
			// Until the value is there. If Astreo ends before, whatever is there is deleted.
			removed: true,
		};
		self.in_store(|db| records::add(db, &row))?;
		let (vault, id) = (self.keys.vault.clone(), row.key.id);
		self.work(
			"keep a key",
			move || vault.put(id, &label, &value),
			move |state, kept| {
				if let Err(failure) = state.key_kept(row, kept) {
					state.delete_value(id);
					state.tell(Update::Failed(failure));
				}
			},
		);
		Ok(())
	}

	fn key_kept(&mut self, row: Row, kept: Result<(), StorageFailure>) -> Result<(), Failure> {
		kept.map_err(KeyFailure::Storage)?;
		let Row { key, own, .. } = row;
		// Both can have changed while the storage was open.
		if self.data.world.project(key.project).is_none() {
			self.delete_value(key.id);
			return Ok(());
		}
		self.check_name(key.project, &key.name)?;
		self.in_store(|db| records::set_removed(db, key.id, false))?;
		let project = key.project;
		let world = &self.data.world;
		self.data.keys.asked.retain(|asked| {
			let of = world.task(asked.task).map(|task| task.project);
			(of, &asked.name) != (Some(project), &key.name)
		});
		self.keys.own.insert(key.id, own);
		self.data.keys.keys.push(key);
		self.tell_asked();
		self.give_keys(project);
		Ok(())
	}

	fn change_key(
		&mut self,
		id: KeyId,
		hosts: &[String],
		value: Option<Secret>,
	) -> Result<(), Failure> {
		let hosts = key_hosts(hosts.iter().map(|host| &**host))?;
		let Some(value) = value else {
			return self.key_changed(id, hosts);
		};
		let Some(key) = self.data.keys.keys.iter().find(|key| key.id == id) else {
			return Ok(());
		};
		let of = self.data.world.project(key.project);
		let label = label(&key.name, of.map_or("", |project| &project.name));
		let vault = self.keys.vault.clone();
		self.work(
			"keep a key",
			move || vault.put(id, &label, &value),
			move |state, kept| {
				let kept = kept.map_err(|failure| KeyFailure::Storage(failure).into());
				if let Err(failure) = kept.and_then(|()| state.key_changed(id, hosts)) {
					state.tell(Update::Failed(failure));
				}
			},
		);
		Ok(())
	}

	fn key_changed(&mut self, id: KeyId, hosts: Vec<String>) -> Result<(), Failure> {
		let Some(position) = self.data.keys.keys.iter().position(|key| key.id == id) else {
			// It was taken out while the storage was open, and maybe after its value was deleted.
			let removed = self.data.keys.removed.as_ref();
			if removed.is_none_or(|key| key.id != id) {
				self.delete_value(id);
			}
			return Ok(());
		};
		let version = self.keys.own.get(&id).map_or(0, |own| own.version) + 1;
		self.in_store(|db| records::change(db, id, &hosts, version))?;
		if let Some(own) = self.keys.own.get_mut(&id) {
			own.version = version;
		}
		let key = &mut self.data.keys.keys[position];
		key.hosts = hosts;
		let project = key.project;
		self.tell_keys();
		self.give_keys(project);
		Ok(())
	}

	fn remove_key(&mut self, id: KeyId) -> Result<(), Failure> {
		let Some(position) = self.data.keys.keys.iter().position(|key| key.id == id) else {
			return Ok(());
		};
		let key = self.data.keys.keys.remove(position);
		let project = key.project;
		self.keys.position = position;
		self.keys.removed_at = Some(Instant::now());
		if let Some(before) = self.data.keys.removed.replace(key) {
			self.delete_value(before.id);
		}
		self.tell_keys();
		// Before anything that can fail: it has to stop working.
		self.give_keys(project);
		self.work(
			"undo of a key",
			|| thread::sleep(UNDO),
			move |state, ()| {
				// It may have come back and gone again meanwhile.
				if (state.keys.removed_at).is_some_and(|at| at.elapsed() >= UNDO) {
					state.forget_removed_key(id);
				}
			},
		);
		self.in_store(|db| records::set_removed(db, id, true))
	}

	pub(super) fn forget_removed_key(&mut self, id: KeyId) {
		if self.data.keys.removed.take_if(|key| key.id == id).is_some() {
			self.delete_value(id);
			self.tell_keys();
		}
	}

	fn undo_remove_key(&mut self) -> Result<(), Failure> {
		let Some(key) = self.data.keys.removed.clone() else {
			return Ok(());
		};
		self.check_name(key.project, &key.name)?;
		self.in_store(|db| records::set_removed(db, key.id, false))?;
		self.data.keys.removed = None;
		let project = key.project;
		let position = self.keys.position.min(self.data.keys.keys.len());
		self.data.keys.keys.insert(position, key);
		self.tell_keys();
		self.give_keys(project);
		Ok(())
	}

	/// Deletes a value, and then what is left of its key. If the storage doesn't let, it is tried again
	/// the next time that Astreo starts.
	fn delete_value(&mut self, id: KeyId) {
		self.keys.own.remove(&id);
		let vault = self.keys.vault.clone();
		self.work(
			"delete a key",
			move || vault.remove(id),
			move |state, removed| {
				let done = removed
					.map_err(|failure| KeyFailure::Storage(failure).into())
					.and_then(|()| state.in_store(|db| records::delete(db, id)));
				if let Err(failure) = done {
					state.tell(Update::Failed(failure));
				}
			},
		);
	}

	/// The project is gone, and its keys with it.
	pub(crate) fn forget_keys(&mut self, project: ProjectId) {
		let keys = &mut self.data.keys;
		let mut gone: Vec<_> = (keys.keys.extract_if(.., |key| key.project == project)).collect();
		gone.extend(keys.removed.take_if(|key| key.project == project));
		if gone.is_empty() {
			return;
		}
		for key in gone {
			if let Err(failure) = self.in_store(|db| records::set_removed(db, key.id, true)) {
				self.tell(Update::Failed(failure));
			}
			self.delete_value(key.id);
		}
		self.tell_keys();
	}

	pub(crate) fn key_used(&mut self, id: KeyId) {
		let now = SystemTime::now();
		if let Some(key) = self.data.keys.keys.iter_mut().find(|key| key.id == id) {
			key.used = Some(now);
			self.tell_keys();
			if let Err(failure) = self.in_store(|db| records::set_used(db, id, now)) {
				self.tell(Update::Failed(failure));
			}
		}
	}

	pub(crate) fn key_asked(&mut self, task: TaskId, name: String, host: String) {
		// It can have been closed meanwhile.
		if self.data.world.task(task).is_some() {
			(self.data.keys.asked).push(AskedKey { task, name, host });
			self.tell_asked();
		}
	}

	/// Nothing of the task runs any more, so nobody waits for what it asked.
	pub(crate) fn forget_asked_keys(&mut self, task: TaskId) {
		let asked = &mut self.data.keys.asked;
		let before = asked.len();
		asked.retain(|asked| asked.task != task);
		if asked.len() != before {
			self.tell_asked();
		}
	}

	/// The page of each project also says what its tasks lack.
	fn tell_asked(&mut self) {
		self.tell_keys();
		let projects: Vec<_> = self.data.world.projects.clone();
		for project in projects {
			let asked = &self.data.keys.asked;
			let missing: Vec<_> = (project.tasks.iter())
				.flat_map(|task| {
					let of_it = asked.iter().filter(|asked| asked.task == task.id);
					of_it.map(|asked| MissingKey {
						name: asked.name.clone(),
						why: task.title.clone(),
					})
				})
				.collect();
			let page = self.data.tasks_pages.get(&project.id);
			if page.map_or(&[][..], |page| &page.missing_keys) != missing {
				self.change_tasks_page(project.id, |page| page.missing_keys = missing);
			}
		}
	}

	/// Where the wall of a task takes its keys from.
	pub(crate) fn task_keys(&self, task: TaskId, agent: Agent) -> TaskKeys {
		let keys = TaskKeys::new(task, agent, self.keys.vault.clone(), self.back());
		keys.set(self.keys_of(task));
		keys
	}

	pub(crate) fn keys_of(&self, task: TaskId) -> Vec<WallKey> {
		let project = self.data.world.task(task).map(|task| task.project);
		let of_it = (self.data.keys.keys.iter()).filter(|key| Some(key.project) == project);
		of_it
			.filter_map(|key| {
				let own = self.keys.own.get(&key.id)?;
				Some(WallKey {
					id: key.id,
					name: key.name.clone(),
					hosts: key.hosts.clone(),
					stand_in: StandIn::of(&own.seed, task.0),
					version: own.version,
				})
			})
			.collect()
	}
}

fn label(name: &str, project: &str) -> String {
	format!("Astreo: {name} ({project})")
}

impl From<KeyFailure> for Failure {
	fn from(failure: KeyFailure) -> Self {
		Self::Key(failure)
	}
}
