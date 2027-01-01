use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::Permissions;
use crate::{ProjectId, StoreError};

/// One that can't be read stays as an error, so that nobody takes it for a project with nothing of its
/// own.
pub(super) fn read(
	db: &Connection,
) -> Result<HashMap<ProjectId, Result<Permissions, StoreError>>, StoreError> {
	let mut query = db.prepare("SELECT project, content FROM permissions")?;
	let rows = query.query_map([], |row| {
		let content: String = row.get(1)?;
		let own = serde_json::from_str(&content).map_err(|error| StoreError::Damaged {
			detail: error.to_string(),
		});
		Ok((ProjectId(row.get(0)?), own))
	})?;
	Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn write(
	db: &Connection,
	project: ProjectId,
	own: Option<&Permissions>,
) -> Result<(), StoreError> {
	match own {
		Some(own) => db.execute(
			"INSERT OR REPLACE INTO permissions (project, content) VALUES (?1, ?2)",
			params![
				project.0,
				serde_json::to_string(own).expect("they are plain data")
			],
		)?,
		None => db.execute("DELETE FROM permissions WHERE project = ?1", [project.0])?,
	};
	Ok(())
}
