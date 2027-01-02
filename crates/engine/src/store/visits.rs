//! Where each agent has looked, and what it found there.

use std::{collections::HashMap, time::SystemTime};

use rusqlite::params;

use super::{
	Store, StoreError,
	records::{from_json, stamp, time, to_json},
};
use crate::{Face, FindingStatus, ProjectId, SpecialistId, TaskId};

/// The ones that are read, which are more than anybody looks at.
const MOST: u32 = 50;

/// Something that an agent found, as it is kept.
pub(crate) struct Kept {
	pub id: i64,
	pub project: ProjectId,
	pub task: String,
	pub face: Face,
	pub text: String,
	pub status: FindingStatus,
	pub at: SystemTime,
}

impl Store {
	pub(crate) fn add_visit(
		&self,
		agent: SpecialistId,
		task: TaskId,
		at: SystemTime,
	) -> Result<(), StoreError> {
		self.db.execute(
			"INSERT INTO visits (agent, task, at) SELECT ?1, ?2, ?3
			WHERE EXISTS (SELECT 1 FROM specialists WHERE id = ?1)
				AND EXISTS (SELECT 1 FROM tasks WHERE id = ?2)",
			params![agent.0, task.0, stamp(at)],
		)?;
		Ok(())
	}

	/// It asks the person until it is mended. Gives its number, if the task is known.
	pub(crate) fn add_finding(
		&self,
		task: TaskId,
		face: Face,
		text: &str,
		at: SystemTime,
	) -> Result<Option<i64>, StoreError> {
		let added = self.db.execute(
			"INSERT INTO findings (task, face, text, fixed, at) SELECT ?1, ?2, ?3, 0, ?4
			WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)",
			params![task.0, to_json(&face), text, stamp(at)],
		)?;
		Ok((added > 0).then(|| self.db.last_insert_rowid()))
	}

	pub(crate) fn mend_finding(&self, id: i64) -> Result<(), StoreError> {
		self.db
			.execute("UPDATE findings SET fixed = 1 WHERE id = ?1", [id])?;
		Ok(())
	}

	/// In how many tasks each agent has looked.
	pub(crate) fn tasks_looked_at(&self) -> Result<HashMap<SpecialistId, u32>, StoreError> {
		let mut query = self
			.db
			.prepare("SELECT agent, COUNT(DISTINCT task) FROM visits GROUP BY agent")?;
		let uses = query.query_map([], |row| Ok((SpecialistId(row.get(0)?), row.get(1)?)))?;
		Ok(uses.collect::<rusqlite::Result<_>>()?)
	}

	/// The last time that each agent looked in each project.
	pub(crate) fn last_visits(
		&self,
	) -> Result<HashMap<(ProjectId, SpecialistId), SystemTime>, StoreError> {
		let mut query = self.db.prepare(
			"SELECT tasks.project, visits.agent, MAX(visits.at)
			FROM visits JOIN tasks ON tasks.id = visits.task
			GROUP BY tasks.project, visits.agent",
		)?;
		let visits = query.query_map([], |row| {
			let of = (ProjectId(row.get(0)?), SpecialistId(row.get(1)?));
			Ok((of, time(row.get(2)?)))
		})?;
		Ok(visits.collect::<rusqlite::Result<_>>()?)
	}

	/// The last ones first.
	pub(crate) fn findings(&self) -> Result<Vec<Kept>, StoreError> {
		let mut query = self.db.prepare(
			"SELECT findings.id, tasks.project, tasks.title, face, text, fixed, at
			FROM findings JOIN tasks ON tasks.id = findings.task
			ORDER BY at DESC, findings.id DESC LIMIT ?1",
		)?;
		let found = query.query_map([MOST], |row| {
			Ok(Kept {
				id: row.get(0)?,
				project: ProjectId(row.get(1)?),
				task: row.get(2)?,
				face: from_json(row, 3)?,
				text: row.get(4)?,
				status: if row.get(5)? {
					FindingStatus::Fixed
				} else {
					FindingStatus::Asks
				},
				at: time(row.get(6)?),
			})
		})?;
		Ok(found.collect::<rusqlite::Result<_>>()?)
	}
}
