//! The table of guardrails: only the ones that somebody made or changed. The ones that Astreo brings
//! come from its code, so a newer Astreo also protects what it has learned to.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::Harnesses;
use crate::{
	ProjectId, StoreError,
	limits::{Guardrail, GuardrailId, Scope},
};

struct Kept {
	id: GuardrailId,
	project: Option<ProjectId>,
	/// Nothing when it was taken out.
	guardrail: Result<Option<Guardrail>, StoreError>,
}

pub(super) fn read(db: &Connection) -> Harnesses {
	match rows(db) {
		Ok(rows) => join(rows),
		Err(error) => Harnesses::new(Err(error), HashMap::new()),
	}
}

fn rows(db: &Connection) -> Result<Vec<Kept>, StoreError> {
	let mut query = db.prepare("SELECT id, project, content FROM guardrails ORDER BY rowid")?;
	let rows = query.query_map([], |row| {
		let content: Option<String> = row.get(2)?;
		let guardrail = content
			.map(|content| serde_json::from_str(&content))
			.transpose();
		Ok(Kept {
			id: GuardrailId(row.get(0)?),
			project: row.get::<_, Option<i64>>(1)?.map(ProjectId),
			guardrail: guardrail.map_err(|error: serde_json::Error| StoreError::Damaged {
				detail: error.to_string(),
			}),
		})
	})?;
	Ok(rows.collect::<Result<_, _>>()?)
}

fn join(rows: Vec<Kept>) -> Harnesses {
	let mut harnesses = Harnesses::default();
	for row in rows {
		let number = row.id.0.strip_prefix('g').and_then(|id| id.parse().ok());
		harnesses.given = harnesses.given.max(number.unwrap_or(0));
		match row.guardrail {
			Ok(guardrail) => harnesses.change(&row.id, guardrail),
			Err(error) => match row.project {
				None => harnesses.everywhere = Err(error),
				Some(project) => {
					harnesses.own.insert(project, Err(error));
				}
			},
		}
	}
	harnesses
}

pub(super) fn write(
	db: &Connection,
	id: &GuardrailId,
	guardrail: Option<&Guardrail>,
) -> Result<(), StoreError> {
	let project = guardrail.and_then(|guardrail| match guardrail.scope {
		Scope::Everywhere => None,
		Scope::Project(project) => Some(project.0),
	});
	let content = guardrail
		.map(|guardrail| serde_json::to_string(guardrail).expect("a guardrail is plain data"));
	db.execute(
		"INSERT INTO guardrails (id, project, content) VALUES (?1, ?2, ?3)
		ON CONFLICT (id) DO UPDATE SET project = ?2, content = ?3",
		params![id.0, project, content],
	)?;
	Ok(())
}
