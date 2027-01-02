//! What is kept of the bots in the database, and how the engine keeps up with it.
//!
//! Each thing is written again only when it is no longer the same `Arc` as the last time.

use std::{
	collections::{HashMap, HashSet},
	sync::Arc,
};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Serialize, de::DeserializeOwned};

use super::{
	Inside, Memory, Said, Talk,
	bring::cut_short,
	left::{Left, Marks},
};
use crate::{BotId, StoreError, Update, engine::State};

/// What there is of the bots besides their rows in the sidebar.
#[derive(Clone, Debug, Default)]
pub struct Kept {
	pub insides: HashMap<BotId, Arc<Inside>>,
	/// Only of those somebody has opened or that have said something.
	pub talks: HashMap<BotId, Arc<Talk>>,
	pub memory: Arc<Memory>,
	/// The last id given to a bot.
	pub(crate) last: i64,
}

/// What was last written.
#[derive(Default)]
pub(super) struct Saved {
	insides: HashMap<BotId, Arc<Inside>>,
	talks: HashMap<BotId, Arc<Talk>>,
	memory: Option<Arc<Memory>>,
	/// What could not be read, which nothing may write over.
	unreadable: HashSet<BotId>,
	/// The rows of each conversation that could not be read, in their order. The others stay where
	/// they are, around them.
	lost: HashMap<BotId, Vec<usize>>,
	memory_unreadable: bool,
	/// What was being done and what waited.
	left: Option<Marks>,
	/// The last save failed and the window was told.
	failing: bool,
}

impl Saved {
	pub fn is_all_read(&self) -> bool {
		self.unreadable.is_empty()
	}

	/// The row of what is at `place` of a conversation.
	fn row(&self, bot: BotId, place: usize) -> usize {
		let lost = self.lost.get(&bot).into_iter().flatten();
		lost.fold(place, |row, lost| row + usize::from(*lost <= row))
	}
}

pub(super) fn from_json<T: DeserializeOwned>(text: &str) -> Result<T, StoreError> {
	serde_json::from_str(text).map_err(|error| StoreError::Damaged {
		detail: error.to_string(),
	})
}

pub(super) fn to_json(value: &impl Serialize) -> String {
	serde_json::to_string(value)
		.expect("what the engine holds has no map with other than text keys")
}

/// A conversation without the rows that can't be read, which are given apart with the first reason.
struct ReadTalk {
	said: Vec<Arc<Said>>,
	lost: Vec<usize>,
	unread: Option<StoreError>,
}

fn read_talk(db: &Connection, bot: BotId) -> Result<ReadTalk, StoreError> {
	let mut query = db.prepare_cached(
		"SELECT position, content FROM bot_talk WHERE bot = ?1 ORDER BY position",
	)?;
	let mut rows = query.query([bot.0])?;
	let mut talk = ReadTalk {
		said: Vec::new(),
		lost: Vec::new(),
		unread: None,
	};
	while let Some(row) = rows.next()? {
		match content(row).and_then(|text| from_json(&text)) {
			Ok(said) => talk.said.push(Arc::new(said)),
			Err(error) => {
				talk.lost.push(row.get::<_, i64>(0)? as usize);
				talk.unread.get_or_insert(error);
			}
		}
	}
	Ok(talk)
}

/// The text in the second column. One that is not text is a row that can't be read, like any other.
pub(super) fn content(row: &Row) -> Result<String, StoreError> {
	Ok(row.get(1)?)
}

impl State {
	/// What they were doing when Astreo was closed comes back, and the rest is where it has to be.
	pub(super) fn load_bots(&mut self) -> Vec<Left> {
		let Some(store) = &self.store else {
			return Vec::new();
		};
		let db = store.db();
		let saved = &mut self.bots.saved;
		let kept = &mut self.data.bots;
		let mut failed = None;
		let mut left = Vec::new();
		let read = (|| -> Result<(), StoreError> {
			let last: Option<i64> = db
				.query_row(
					"SELECT seq FROM sqlite_sequence WHERE name = 'bots'",
					[],
					|row| row.get(0),
				)
				.optional()?;
			kept.last = last.unwrap_or(0);
			let mut query = db.prepare("SELECT bot, content FROM bot_insides")?;
			let mut rows = query.query([])?;
			while let Some(row) = rows.next()? {
				let bot = BotId(row.get(0)?);
				match content(row).and_then(|text| from_json::<Inside>(&text)) {
					Ok(inside) => {
						let inside = Arc::new(inside);
						saved.insides.insert(bot, inside.clone());
						kept.insides.insert(bot, inside);
					}
					Err(error) => {
						saved.unreadable.insert(bot);
						failed = Some(error);
					}
				}
			}
			let memory: Option<String> = db
				.query_row("SELECT content FROM memory", [], |row| row.get(0))
				.optional()?;
			match memory.map(|text| from_json::<Memory>(&text)) {
				Some(Ok(memory)) => kept.memory = Arc::new(memory),
				Some(Err(error)) => {
					saved.memory_unreadable = true;
					failed = Some(error);
				}
				None => {}
			}
			saved.memory = Some(kept.memory.clone());
			let doing: Option<String> = db
				.query_row("SELECT content FROM bot_left", [], |row| row.get(0))
				.optional()?;
			match doing.map(|text| from_json(&text)) {
				Some(Ok(doing)) => left = doing,
				Some(Err(error)) => failed = Some(error),
				None => {}
			}
			Ok(())
		})();
		if read.is_err() {
			// Nobody knows what there is, so nothing takes its place.
			let bots = self.data.world.bots.iter().map(|bot| bot.id);
			let lost = bots.filter(|bot| !kept.insides.contains_key(bot));
			saved.unreadable.extend(lost);
			saved.memory_unreadable |= saved.memory.is_none();
		}
		if let Some(error) = read.err().or(failed) {
			self.tell(Update::Failed(error.into()));
		}
		left
	}

	/// Brings what was said with a bot from the disk, if it is not here yet. False when it can't be
	/// read.
	pub(super) fn load_talk(&mut self, bot: BotId) -> bool {
		if self.data.bots.talks.contains_key(&bot) {
			return true;
		}
		let Some(store) = &self.store else {
			return true;
		};
		match read_talk(store.db(), bot) {
			Ok(ReadTalk { said, lost, unread }) => {
				let talk = Arc::new(Talk { said });
				self.bots.saved.talks.insert(bot, talk.clone());
				self.bots.saved.lost.insert(bot, lost);
				let mut talk = Talk::clone(&talk);
				cut_short(&mut talk.said);
				self.data.bots.talks.insert(bot, Arc::new(talk));
				if let Some(error) = unread {
					self.tell(Update::Failed(error.into()));
				}
				true
			}
			Err(error) => {
				self.tell(Update::Failed(error.into()));
				false
			}
		}
	}

	/// Writes down what changed since the last time. The engine calls it after each message.
	pub(crate) fn save_bots(&mut self) {
		self.save_harness_talks();
		let Some(store) = &self.store else {
			return;
		};
		let kept = &self.data.bots;
		let saved = &self.bots.saved;
		let same_insides = kept.insides.len() == saved.insides.len()
			&& kept.insides.iter().all(|(bot, inside)| {
				saved
					.insides
					.get(bot)
					.is_some_and(|old| Arc::ptr_eq(old, inside))
			});
		let same_talks = kept.talks.iter().all(|(bot, talk)| {
			saved
				.talks
				.get(bot)
				.is_some_and(|old| Arc::ptr_eq(old, talk))
		});
		let same_memory = saved
			.memory
			.as_ref()
			.is_some_and(|old| Arc::ptr_eq(old, &kept.memory));
		let marks = self.left_marks();
		let same_left = saved.left.as_ref() == Some(&marks);
		if same_insides && same_talks && same_memory && same_left {
			return;
		}
		let mut talks = saved.talks.clone();
		let written = (|| -> Result<(), StoreError> {
			let db = store.db().unchecked_transaction()?;
			for bot in saved.insides.keys() {
				if !kept.insides.contains_key(bot) {
					db.execute("DELETE FROM bot_insides WHERE bot = ?1", [bot.0])?;
					db.execute("DELETE FROM bot_talk WHERE bot = ?1", [bot.0])?;
					talks.remove(bot);
				}
			}
			for (bot, inside) in &kept.insides {
				let old = saved.insides.get(bot);
				if old.is_some_and(|old| Arc::ptr_eq(old, inside)) || saved.unreadable.contains(bot)
				{
					continue;
				}
				db.prepare_cached(
					"INSERT OR REPLACE INTO bot_insides (bot, content) VALUES (?1, ?2)",
				)?
				.execute(params![bot.0, to_json(&**inside)])?;
			}
			for (bot, talk) in &kept.talks {
				let old = saved.talks.get(bot);
				if old.is_some_and(|old| Arc::ptr_eq(old, talk)) {
					continue;
				}
				let before = old.map_or(&[][..], |old| &old.said);
				let unfinished = self.bots.unfinished(*bot);
				let mut done = talk.said.clone();
				for (place, said) in talk.said.iter().enumerate() {
					let known = before.get(place);
					if known.is_some_and(|known| Arc::ptr_eq(known, said)) {
						continue;
					}
					if unfinished == Some(place) && known.is_some() {
						// What is on the disk is what was there, so it is written when it ends.
						done[place] = before[place].clone();
						continue;
					}
					db.prepare_cached(
						"INSERT OR REPLACE INTO bot_talk (bot, position, content)
						VALUES (?1, ?2, ?3)",
					)?
					.execute(params![
						bot.0,
						saved.row(*bot, place) as i64,
						to_json(&**said)
					])?;
				}
				let talk = if unfinished.is_some() {
					Arc::new(Talk { said: done })
				} else {
					talk.clone()
				};
				talks.insert(*bot, talk);
			}
			if !same_memory && !saved.memory_unreadable {
				db.execute(
					"INSERT OR REPLACE INTO memory (id, content) VALUES (1, ?1)",
					[to_json(&*kept.memory)],
				)?;
			}
			if !same_left {
				db.execute(
					"INSERT OR REPLACE INTO bot_left (id, content) VALUES (1, ?1)",
					[to_json(&self.left())],
				)?;
			}
			db.commit()?;
			Ok(())
		})();
		let saved = &mut self.bots.saved;
		match written {
			Ok(()) => {
				saved.insides.clone_from(&self.data.bots.insides);
				saved.talks = talks;
				saved.memory = Some(self.data.bots.memory.clone());
				saved.left = Some(marks);
				saved.failing = false;
			}
			// It is tried again after the next message, and told once.
			Err(error) => {
				if !std::mem::replace(&mut saved.failing, true) {
					self.tell(Update::Failed(error.into()));
				}
			}
		}
	}
}
