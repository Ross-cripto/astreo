//! What is kept of a review. Each thing is written when it changes, and by itself.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use super::{Note, ReviewData, Sent};
use crate::{
	StoreError, TaskId,
	audit::Fact,
	plan::Plan,
	store::{from_json, readable},
};

pub(super) fn read(
	db: &Connection,
	task: TaskId,
	unread: &mut Option<StoreError>,
) -> Result<ReviewData, StoreError> {
	let notes = all::<Note>(
		db,
		"SELECT content FROM notes WHERE task = ?1 ORDER BY id",
		task,
		unread,
	)?;
	let log = all::<Fact>(
		db,
		"SELECT content FROM facts WHERE task = ?1 ORDER BY id",
		task,
		unread,
	)?;
	let plan = all::<Plan>(
		db,
		"SELECT content FROM plans WHERE task = ?1",
		task,
		unread,
	)?;
	let sent = all::<(String, Sent)>(
		db,
		"SELECT content FROM sent WHERE task = ?1 ORDER BY id",
		task,
		unread,
	)?;
	let mut data = ReviewData {
		notes: notes.into_iter().map(Arc::new).collect(),
		plan: plan.into_iter().next().map(Arc::new),
		sent: Arc::new(sent.into_iter().collect()),
		..ReviewData::default()
	};
	data.facts.log = log;
	Ok(data)
}

fn all<T: DeserializeOwned>(
	db: &Connection,
	sql: &str,
	task: TaskId,
	unread: &mut Option<StoreError>,
) -> Result<Vec<T>, StoreError> {
	let mut query = db.prepare_cached(sql)?;
	readable(query.query_map([task.0], |row| from_json(row, 0))?, unread)
}

fn to_json(value: &impl Serialize) -> String {
	serde_json::to_string(value).expect("what a review holds has no map")
}

pub(super) fn last_note(db: &Connection, task: TaskId) -> Result<i64, StoreError> {
	let last = db
		.prepare_cached("SELECT last_note FROM tasks WHERE id = ?1")?
		.query_row([task.0], |row| row.get(0))
		.optional()?;
	Ok(last.unwrap_or(0))
}

/// Writes the notes that are not the same as in `old`, which is what was last written.
pub(crate) fn save_notes(
	db: &Connection,
	task: TaskId,
	old: &[Arc<Note>],
	new: &[Arc<Note>],
) -> Result<(), StoreError> {
	for gone in old {
		if new.iter().all(|note| note.id != gone.id) {
			db.execute(
				"DELETE FROM notes WHERE task = ?1 AND id = ?2",
				params![task.0, gone.id.0],
			)?;
		}
	}
	for note in new {
		if old.iter().any(|known| Arc::ptr_eq(known, note)) {
			continue;
		}
		db.execute(
			"INSERT OR REPLACE INTO notes (task, id, content) VALUES (?1, ?2, ?3)",
			params![task.0, note.id.0, to_json(note)],
		)?;
		db.execute(
			"UPDATE tasks SET last_note = max(last_note, ?2) WHERE id = ?1",
			params![task.0, note.id.0],
		)?;
	}
	Ok(())
}

/// Adds a fact in the place of those that it makes old.
pub(super) fn save_facts(
	db: &Connection,
	task: TaskId,
	old: &[Fact],
	new: &[Fact],
) -> Result<(), StoreError> {
	let transaction = db.unchecked_transaction()?;
	for old in old {
		transaction.execute(
			"DELETE FROM facts WHERE task = ?1 AND content = ?2",
			params![task.0, to_json(old)],
		)?;
	}
	for new in new {
		transaction.execute(
			"INSERT INTO facts (task, content) VALUES (?1, ?2)",
			params![task.0, to_json(new)],
		)?;
	}
	transaction.commit()?;
	Ok(())
}

/// Writes a fact again where it was.
pub(super) fn change_fact(
	db: &Connection,
	task: TaskId,
	old: &Fact,
	new: &Fact,
) -> Result<(), StoreError> {
	db.execute(
		"UPDATE facts SET content = ?3 WHERE task = ?1 AND content = ?2",
		params![task.0, to_json(old), to_json(new)],
	)?;
	Ok(())
}

pub(super) fn save_plan(db: &Connection, task: TaskId, plan: &Plan) -> Result<(), StoreError> {
	db.execute(
		"INSERT OR REPLACE INTO plans (task, content) VALUES (?1, ?2)",
		params![task.0, to_json(plan)],
	)?;
	Ok(())
}

pub(super) fn save_sent(
	db: &Connection,
	task: TaskId,
	text: &str,
	sent: &Sent,
) -> Result<(), StoreError> {
	db.execute(
		"INSERT INTO sent (task, content) VALUES (?1, ?2)",
		params![task.0, to_json(&(text, sent))],
	)?;
	Ok(())
}
