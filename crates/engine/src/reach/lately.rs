//! What the person used lately, so it is found first.

use std::{
	collections::HashMap,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, params};

use crate::StoreError;

/// When each thing was last used, by the name the window gives it.
pub type Lately = HashMap<String, SystemTime>;

const MOST: usize = 300;

pub(super) fn read(db: &Connection) -> Result<Lately, StoreError> {
	Ok(db
		.prepare("SELECT thing, used_at FROM lately ORDER BY used_at DESC LIMIT ?1")?
		.query_map([MOST as i64], |row| {
			let at: i64 = row.get(1)?;
			Ok((
				row.get(0)?,
				UNIX_EPOCH + Duration::from_secs(at.max(0) as u64),
			))
		})?
		.collect::<Result<_, _>>()?)
}

pub(super) fn write(db: &Connection, thing: &str, at: SystemTime) -> Result<(), StoreError> {
	let at = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
	db.execute(
		"INSERT OR REPLACE INTO lately (thing, used_at) VALUES (?1, ?2)",
		params![thing, at as i64],
	)?;
	db.execute(
		"DELETE FROM lately WHERE thing NOT IN
			(SELECT thing FROM lately ORDER BY used_at DESC LIMIT ?1)",
		[MOST as i64],
	)?;
	Ok(())
}
