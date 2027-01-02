use std::time::{Duration, SystemTime};

use rusqlite::{Connection, params};

use super::Key;
use crate::{ProjectId, StoreError, sandbox::KeyId};

/// What is kept of a key besides what the person sees.
pub(super) struct Own {
	/// What its stand-ins are made from.
	pub seed: [u8; 32],
	pub version: u32,
}

/// A key as it is in the database, and whether it is there only until its value is deleted.
pub(super) struct Row {
	pub key: Key,
	pub own: Own,
	pub removed: bool,
}

fn seconds(time: SystemTime) -> i64 {
	let since = time.duration_since(SystemTime::UNIX_EPOCH);
	since.map_or(0, |since| since.as_secs() as i64)
}

pub(super) fn all(db: &Connection) -> Result<Vec<Row>, StoreError> {
	let mut statement = db.prepare(
		"SELECT id, project, name, hosts, seed, version, used, removed FROM keys ORDER BY rowid",
	)?;
	let mut rows = statement.query([])?;
	let mut out = Vec::new();
	while let Some(row) = rows.next()? {
		let damaged = || StoreError::Damaged {
			detail: "a key".into(),
		};
		let used: Option<u32> = row.get(6)?;
		out.push(Row {
			key: Key {
				id: KeyId::read(&row.get::<_, String>(0)?).ok_or_else(damaged)?,
				project: ProjectId(row.get(1)?),
				name: row.get(2)?,
				hosts: (row.get::<_, String>(3)?.split(' '))
					.map(str::to_owned)
					.collect(),
				used: used.map(|used| SystemTime::UNIX_EPOCH + Duration::from_secs(used.into())),
			},
			own: Own {
				seed: row.get(4)?,
				version: row.get(5)?,
			},
			removed: row.get(7)?,
		});
	}
	Ok(out)
}

pub(super) fn add(db: &Connection, row: &Row) -> Result<(), StoreError> {
	db.execute(
		"INSERT INTO keys (id, project, name, hosts, seed, version, removed) VALUES (?, ?, ?, ?, ?, ?, ?)",
		params![
			row.key.id.to_string(),
			row.key.project.0,
			row.key.name,
			row.key.hosts.join(" "),
			row.own.seed,
			row.own.version,
			row.removed,
		],
	)?;
	Ok(())
}

pub(super) fn change(
	db: &Connection,
	key: KeyId,
	hosts: &[String],
	version: u32,
) -> Result<(), StoreError> {
	db.execute(
		"UPDATE keys SET hosts = ?, version = ? WHERE id = ?",
		params![hosts.join(" "), version, key.to_string()],
	)?;
	Ok(())
}

pub(super) fn set_removed(db: &Connection, key: KeyId, removed: bool) -> Result<(), StoreError> {
	db.execute(
		"UPDATE keys SET removed = ? WHERE id = ?",
		params![removed, key.to_string()],
	)?;
	Ok(())
}

pub(super) fn set_used(db: &Connection, key: KeyId, used: SystemTime) -> Result<(), StoreError> {
	db.execute(
		"UPDATE keys SET used = ? WHERE id = ?",
		params![seconds(used), key.to_string()],
	)?;
	Ok(())
}

pub(super) fn delete(db: &Connection, key: KeyId) -> Result<(), StoreError> {
	db.execute("DELETE FROM keys WHERE id = ?", [key.to_string()])?;
	Ok(())
}
