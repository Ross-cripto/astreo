use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::OwnPermissions;
use crate::{ProjectId, StoreError};

/// One that can't be read stays as an error, so that nobody takes it for a project with nothing of its
/// own.
pub(super) fn read(
	db: &Connection,
) -> Result<HashMap<ProjectId, Result<OwnPermissions, StoreError>>, StoreError> {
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
	own: Option<&OwnPermissions>,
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

/// Each of them by its name, and not a list: two changes made at once are joined name by name. One that
/// is not there is asked for.
pub(super) mod each {
	use std::collections::BTreeMap;

	use serde::{Deserialize, Deserializer, Serialize, Serializer};

	use crate::plan::Delicate;

	pub fn serialize<S: Serializer>(plan: &[Delicate], to: S) -> Result<S::Ok, S::Error> {
		let each = Delicate::ALL.map(|delicate| (delicate, plan.contains(&delicate)));
		BTreeMap::from(each).serialize(to)
	}

	pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Delicate>, D::Error> {
		let each = BTreeMap::<Delicate, bool>::deserialize(from)?;
		let asks = |delicate: &Delicate| each.get(delicate) != Some(&false);
		Ok(Delicate::ALL.into_iter().filter(asks).collect())
	}
}
