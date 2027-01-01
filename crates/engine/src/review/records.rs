//! What is kept of a review. Each thing is written when it changes, and by itself.

use std::sync::Arc;

use rusqlite::{Connection, params, types::Type};
use serde::{Serialize, de::DeserializeOwned};

use super::{Note, ReviewData, Sent};
use crate::{NoteId, StoreError, TaskId, audit::Fact, plan::Plan};

pub(super) fn read(db: &Connection, task: TaskId) -> Result<ReviewData, StoreError> {
	let notes = all::<Note>(
		db,
		"SELECT content FROM notes WHERE task = ?1 ORDER BY id",
		task,
	)?;
	let log = all::<Fact>(
		db,
		"SELECT content FROM facts WHERE task = ?1 ORDER BY id",
		task,
	)?;
	let plan = all::<Plan>(db, "SELECT content FROM plans WHERE task = ?1", task)?;
	let sent = all::<(String, Sent)>(
		db,
		"SELECT content FROM sent WHERE task = ?1 ORDER BY id",
		task,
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
) -> Result<Vec<T>, StoreError> {
	Ok(db
		.prepare_cached(sql)?
		.query_map([task.0], |row| {
			let text: String = row.get(0)?;
			serde_json::from_str(&text).map_err(|error| {
				rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
			})
		})?
		.collect::<Result<_, _>>()?)
}

fn to_json(value: &impl Serialize) -> String {
	serde_json::to_string(value).expect("what a review holds has no map")
}

pub(super) fn save_note(db: &Connection, task: TaskId, note: &Note) -> Result<(), StoreError> {
	db.execute(
		"INSERT OR REPLACE INTO notes (task, id, content) VALUES (?1, ?2, ?3)",
		params![task.0, note.id.0, to_json(note)],
	)?;
	Ok(())
}

pub(super) fn remove_note(db: &Connection, task: TaskId, note: NoteId) -> Result<(), StoreError> {
	db.execute(
		"DELETE FROM notes WHERE task = ?1 AND id = ?2",
		params![task.0, note.0],
	)?;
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
