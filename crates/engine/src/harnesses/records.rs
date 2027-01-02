//! The table of guardrails: only the ones that somebody made or changed. The ones that Astreo brings
//! come from its code, so a newer Astreo also protects what it has learned to.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use super::{Damaged, Harnesses};
use crate::{
	ProjectId, StoreError,
	limits::{Guardrail, GuardrailId, Name, Scope, Starting},
};

struct Kept {
	id: GuardrailId,
	project: Option<ProjectId>,
	/// The one of what can't be read, if that much can.
	name: Option<Name>,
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
		let guardrail = content.as_deref().map(serde_json::from_str).transpose();
		let name = match &guardrail {
			Ok(_) => None,
			Err(_) => content.as_deref().and_then(name),
		};
		Ok(Kept {
			id: GuardrailId(row.get(0)?),
			project: row.get::<_, Option<i64>>(1)?.map(ProjectId),
			name,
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
			Err(error) => {
				let scope = match row.project {
					None => {
						harnesses.everywhere = Err(error);
						Scope::Everywhere
					}
					Some(project) => {
						harnesses.own.insert(project, Err(error));
						Scope::Project(project)
					}
				};
				let name = row.name.or_else(|| {
					let brought = Starting::named(&row.id)?;
					Some(Name::Starting(brought))
				});
				let id = row.id;
				harnesses.damaged.push(Damaged { id, scope, name });
			}
		}
	}
	harnesses
}

fn name(content: &str) -> Option<Name> {
	let content: serde_json::Value = serde_json::from_str(content).ok()?;
	serde_json::from_value(content.get("name")?.clone()).ok()
}

/// As if nobody had touched it: one that Astreo brings is again as it brings it, and the number of
/// another is never given again.
pub(super) fn forget(db: &Connection, id: &GuardrailId) -> Result<(), StoreError> {
	if Starting::named(id).is_some() {
		db.execute("DELETE FROM guardrails WHERE id = ?1", [&id.0])?;
		return Ok(());
	}
	write(db, id, None)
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
