use std::{collections::HashMap, time::SystemTime};

use super::{PDF, audit::facts_at, plan};
use crate::{FileChange, Note, Review, ReviewData, Row, TaskId};

/// The task whose plan waits for a yes.
pub const BIZUM: TaskId = TaskId(4);

pub(super) fn reviews(now: SystemTime) -> HashMap<TaskId, ReviewData> {
	let pdf = ReviewData {
		facts: facts_at(now),
		..ReviewData::default()
	};
	let bizum = ReviewData {
		plan: Some(plan().into()),
		..ReviewData::default()
	};
	HashMap::from([(PDF, pdf), (BIZUM, bizum)])
}

/// What there is to review in a task of the sample.
pub fn review(task: TaskId, now: SystemTime) -> Review {
	review_of(reviews(now).remove(&task).unwrap_or_default())
}

/// What is shown of it beside the changes of the example.
pub fn review_of(data: ReviewData) -> Review {
	let changes = super::changes();
	Review {
		audit: (!data.facts.log.is_empty()).then(|| data.facts.audit(&changes).into()),
		plan: data.plan,
		..Review::default()
	}
}

/// The note that waits to be sent about the long recipes, in `src/receta/Pasos.tsx`.
pub fn note(file: &FileChange) -> Option<Note> {
	let rows = file
		.rows
		.iter()
		.enumerate()
		.filter_map(|(at, row)| match row {
			Row::Line(line) if (7..=9).contains(&line.number) && line.words.is_empty() => {
				Some((at, line))
			}
			_ => None,
		});
	let added = rows.filter(|(_, line)| line.change == crate::LineChange::Added);
	let text = "Con pasos muy largos, 12 no caben en una hoja. ¿Puede cortar por la altura?";
	Note::new(file, added.map(|(at, _)| at), text.into())
}
