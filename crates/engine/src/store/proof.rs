//! What is proved of the agents of the person, and what the ones of the market found when they were
//! tried.

use std::time::SystemTime;

use rusqlite::{Row, params, types::ValueRef};

use super::{
	Store, StoreError,
	records::{from_json, stamp, time, to_json},
};
use crate::{
	ProjectId, SpecialistId, TaskId,
	agents::proof::{Escape, Glance, Proof},
};

/// The ones that are read to compare two agents, which is done with the last ones.
const MOST: u32 = 200;

/// What an agent saw in a task, and when.
pub(crate) struct Seen {
	pub task: TaskId,
	pub title: String,
	pub glance: Glance,
	pub at: SystemTime,
}

fn seen(row: &Row) -> rusqlite::Result<Seen> {
	Ok(Seen {
		task: TaskId(row.get(0)?),
		title: row.get(1)?,
		glance: from_json(row, 2)?,
		at: time(row.get(3)?),
	})
}

impl Store {
	/// What an agent saw and said the last time that it looked at a task.
	pub(crate) fn keep_glance(
		&self,
		agent: SpecialistId,
		task: TaskId,
		glance: &Glance,
	) -> Result<(), StoreError> {
		self.db.execute(
			"UPDATE visits SET glance = ?3
			WHERE id = (SELECT MAX(id) FROM visits WHERE agent = ?1 AND task = ?2)",
			params![agent.0, task.0, to_json(glance)],
		)?;
		Ok(())
	}

	/// Each time that an agent looked at a task, the last one first. Without a glance, what it said
	/// then is not known.
	pub(crate) fn looks_at(
		&self,
		task: TaskId,
	) -> Result<Vec<(SpecialistId, Option<Glance>)>, StoreError> {
		let mut query = self
			.db
			.prepare_cached("SELECT agent, glance FROM visits WHERE task = ?1 ORDER BY id DESC")?;
		let looks = query.query_map([task.0], |row| {
			let has_glance = row.get_ref(1)? != ValueRef::Null;
			let glance = has_glance.then(|| from_json(row, 1)).transpose()?;
			Ok((SpecialistId(row.get(0)?), glance))
		})?;
		Ok(looks.collect::<rusqlite::Result<_>>()?)
	}

	/// What an agent saw in the last tasks it looked at, the last one first.
	pub(crate) fn glances_of(&self, agent: SpecialistId) -> Result<Vec<Seen>, StoreError> {
		let mut query = self.db.prepare_cached(
			"SELECT visits.task, tasks.title, visits.glance, visits.at
			FROM visits JOIN tasks ON tasks.id = visits.task
			WHERE visits.agent = ?1 AND visits.glance IS NOT NULL
			ORDER BY visits.id DESC LIMIT ?2",
		)?;
		let glances = query.query_map(params![agent.0, MOST], seen)?;
		Ok(glances.collect::<rusqlite::Result<_>>()?)
	}

	/// What an agent of the market found in a task where it was only tried, in place of what it found
	/// there before.
	pub(crate) fn keep_trial(
		&self,
		listing: &str,
		task: TaskId,
		glance: &Glance,
		at: SystemTime,
	) -> Result<(), StoreError> {
		self.db.execute(
			"INSERT OR REPLACE INTO trials (listing, task, glance, at) SELECT ?1, ?2, ?3, ?4
			WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?2)",
			params![listing, task.0, to_json(glance), stamp(at)],
		)?;
		Ok(())
	}

	/// The tasks where one was tried, the last one first.
	pub(crate) fn trials_of(&self, listing: &str) -> Result<Vec<Seen>, StoreError> {
		let mut query = self.db.prepare_cached(
			"SELECT trials.task, tasks.title, trials.glance, trials.at
			FROM trials JOIN tasks ON tasks.id = trials.task
			WHERE trials.listing = ?1
			ORDER BY trials.at DESC LIMIT ?2",
		)?;
		let trials = query.query_map(params![listing, MOST], seen)?;
		Ok(trials.collect::<rusqlite::Result<_>>()?)
	}

	/// Something got away from an agent. The same thing counts once.
	pub(crate) fn add_escape(
		&self,
		agent: SpecialistId,
		task: TaskId,
		what: &str,
		proof: &Proof,
		at: SystemTime,
	) -> Result<(), StoreError> {
		self.db.execute(
			"INSERT OR IGNORE INTO escapes (agent, task, what, proof, at) SELECT ?1, ?2, ?3, ?4, ?5
			WHERE EXISTS (SELECT 1 FROM specialists WHERE id = ?1)
				AND EXISTS (SELECT 1 FROM tasks WHERE id = ?2)",
			params![agent.0, task.0, what, to_json(proof), stamp(at)],
		)?;
		Ok(())
	}

	pub(crate) fn forget_escape(
		&self,
		agent: SpecialistId,
		task: TaskId,
		what: &str,
	) -> Result<(), StoreError> {
		self.db.execute(
			"DELETE FROM escapes WHERE agent = ?1 AND task = ?2 AND what = ?3",
			params![agent.0, task.0, what],
		)?;
		Ok(())
	}

	/// The last one first.
	pub(crate) fn escapes(&self) -> Result<Vec<Escape>, StoreError> {
		let mut query = self.db.prepare_cached(
			"SELECT escapes.agent, escapes.task, tasks.project, tasks.title, escapes.proof, escapes.at
			FROM escapes JOIN tasks ON tasks.id = escapes.task
			ORDER BY escapes.at DESC, escapes.agent, escapes.task, escapes.what",
		)?;
		let escapes = query.query_map([], |row| {
			Ok(Escape {
				agent: SpecialistId(row.get(0)?),
				task: TaskId(row.get(1)?),
				project: ProjectId(row.get(2)?),
				title: row.get(3)?,
				proof: from_json(row, 4)?,
				at: time(row.get(5)?),
			})
		})?;
		Ok(escapes.collect::<rusqlite::Result<_>>()?)
	}

	/// An agent of the market that the person does not want to be told of again.
	pub(crate) fn decline(&self, listing: &str) -> Result<(), StoreError> {
		self.db.execute(
			"INSERT OR IGNORE INTO declined (listing) VALUES (?1)",
			[listing],
		)?;
		Ok(())
	}

	pub(crate) fn declined(&self) -> Result<Vec<String>, StoreError> {
		let mut query = self.db.prepare_cached("SELECT listing FROM declined")?;
		let declined = query.query_map([], |row| row.get(0))?;
		Ok(declined.collect::<rusqlite::Result<_>>()?)
	}
}
