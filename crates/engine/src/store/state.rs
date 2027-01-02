//! How the engine's state and the store keep up with each other.

use std::{collections::hash_map::Entry, sync::Arc, time::SystemTime};

use super::{Settings, Store, StoreError, records};
use crate::{TaskId, Update, desk::Kept, engine::State, release::Order};

impl State {
	/// Writes down what changed since the last time. The engine calls it after each message.
	pub(crate) fn save(&mut self) {
		if self.store.is_none() {
			return;
		}
		self.join_stored_conversations();
		self.apply_read_marks();
		let Some(store) = &mut self.store else {
			return;
		};
		let data = &self.data;
		let written = (|| -> Result<(), StoreError> {
			let transaction = store.db.unchecked_transaction()?;
			records::save_world(&transaction, &store.saved.world, &data.world)?;
			for (&task, conversation) in &data.conversations {
				let old = store.saved.conversations.get(&task);
				if old.is_some_and(|old| Arc::ptr_eq(old, conversation))
					|| store.unreadable.contains(&task)
					// Work that was still going when its project was removed.
					|| !records::task_exists(&transaction, task)?
				{
					continue;
				}
				records::save_conversation(
					&transaction,
					task,
					old.map(|old| &**old),
					conversation,
				)?;
			}
			for (&task, place) in &self.places.of {
				if place.kept != place.saved && records::task_exists(&transaction, task)? {
					records::save_place(&transaction, task, &place.kept)?;
				}
			}
			transaction.commit()?;
			Ok(())
		})();
		match written {
			Ok(()) => {
				store.saved.world.clone_from(&data.world);
				store.saved.conversations.clone_from(&data.conversations);
				store.failing = false;
				for place in self.places.of.values_mut() {
					if place.saved != place.kept {
						place.saved.clone_from(&place.kept);
					}
				}
			}
			// What was not written is tried again after the next message; it is told once.
			Err(error) => {
				if !std::mem::replace(&mut store.failing, true) {
					self.tell(Update::Failed(error.into()));
				}
			}
		}
	}

	/// Brings a task's conversation from the disk, if it is not here yet. Anything that reads or adds
	/// to one calls this first. False when there is no such task or it can't be read.
	pub(crate) fn load_conversation(&mut self, task: TaskId) -> bool {
		let Some(store) = &mut self.store else {
			return true;
		};
		if self.data.conversations.contains_key(&task) {
			return true;
		}
		// A task made by this very message is not in the tables yet.
		let known = self.data.world.task(task).is_some();
		let found = records::task_exists(&store.db, task).and_then(|stored| {
			(stored || known)
				.then(|| records::conversation(&store.db, task))
				.transpose()
		});
		match found {
			Ok(Some(conversation)) => {
				let conversation = Arc::new(conversation);
				// A new task has nothing stored, and so nothing that is already saved.
				if !conversation.entries.is_empty() || !conversation.model.is_empty() {
					store.saved.conversations.insert(task, conversation.clone());
				}
				self.data.conversations.insert(task, conversation);
				true
			}
			Ok(None) => false,
			Err(error) => {
				store.unreadable.insert(task);
				self.tell(Update::Failed(error.into()));
				false
			}
		}
	}

	/// A conversation that some part started without loading the stored one goes after it, instead of
	/// on top of it.
	fn join_stored_conversations(&mut self) {
		let Some(store) = &mut self.store else {
			return;
		};
		let mut joined = Vec::new();
		for (&task, conversation) in &mut self.data.conversations {
			if store.saved.conversations.contains_key(&task) || store.unreadable.contains(&task) {
				continue;
			}
			match records::conversation(&store.db, task) {
				Ok(stored) if stored.entries.is_empty() => {}
				Ok(mut stored) => {
					store
						.saved
						.conversations
						.insert(task, Arc::new(stored.clone()));
					let new = Arc::make_mut(conversation);
					stored.entries.append(&mut new.entries);
					new.entries = stored.entries;
					if new.model.is_empty() {
						new.model = stored.model;
						new.context = stored.context;
						new.ready = stored.ready;
					}
					joined.push(task);
				}
				Err(_) => {
					store.unreadable.insert(task);
				}
			}
		}
		for task in joined {
			self.tell_conversation(task);
		}
	}

	/// Changes come from the project's files, without the ticks: those are the store's.
	fn apply_read_marks(&mut self) {
		let Some(store) = &mut self.store else {
			return;
		};
		let mut ticked = Vec::new();
		let mut failed = None;
		for (&task, changes) in &mut self.data.changes {
			let seen = store.saved.changes.entry(task);
			if matches!(&seen, Entry::Occupied(seen) if Arc::ptr_eq(seen.get(), changes)) {
				continue;
			}
			match records::marks(&store.db, task) {
				Ok(marks) => {
					let wanted = |file: &crate::FileChange| {
						marks.get(&file.path) == Some(&(file.version as i64))
					};
					if changes.files.iter().any(|file| file.read != wanted(file)) {
						for file in &mut Arc::make_mut(changes).files {
							let read = wanted(file);
							if file.read != read {
								Arc::make_mut(file).read = read;
							}
						}
						ticked.push(task);
					}
				}
				Err(error) => failed = Some(error),
			}
			seen.insert_entry(changes.clone());
		}
		for task in ticked {
			self.tell_changes(task);
		}
		if let Some(error) = failed {
			self.tell(Update::Failed(error.into()));
		}
	}

	pub(crate) fn stored_place(&self, task: TaskId) -> Result<Kept, StoreError> {
		match &self.store {
			Some(store) => records::place(&store.db, task),
			None => Ok(Kept::default()),
		}
	}

	pub(crate) fn save_mark(&mut self, task: TaskId, path: &str, read: bool) {
		let Some(Store { db, .. }) = &self.store else {
			return;
		};
		let version = self
			.data
			.changes
			.get(&task)
			.and_then(|changes| changes.files.iter().find(|file| file.path == path))
			.filter(|_| read)
			.map(|file| file.version as i64);
		if let Err(error) = records::save_mark(db, task, path, version) {
			self.tell(Update::Failed(error.into()));
		}
	}

	/// The photo is not for who asks to choose.
	pub(crate) fn settings_asked(&mut self, settings: Settings) {
		let photo = self.settings.photo.clone();
		self.set_settings(Settings { photo, ..settings });
		self.change_limits();
		self.start_waiting();
		self.start_queued();
		self.settle_accounts(SystemTime::now());
	}

	pub(crate) fn set_settings(&mut self, settings: Settings) {
		if let Some(store) = &self.store
			&& let Err(error) = records::save_settings(&store.db, &settings)
		{
			self.tell(Update::Failed(error.into()));
		}
		let days = self.settings.close_after_days;
		self.settings = settings;
		self.tell_settings();
		self.order_releases(Order::Alone(self.settings.update_alone));
		if self.settings.close_after_days != days {
			self.close_all_due();
			self.close_merged_when_due();
		}
	}

	pub(crate) fn tell_settings(&self) {
		self.tell(Update::Settings(Arc::new(self.settings.clone())));
	}
}
