use std::{collections::HashMap, time::SystemTime};

use super::{plan, review_of};
use crate::{
	FileChange, Note, Review, ReviewData, Row, TaskId,
	audit::{Audit, Facts},
	example::facts_at,
};

/// The task whose plan waits for a yes.
pub const BIZUM: TaskId = TaskId(4);

/// The one that waits for a yes, besides the one of the example.
pub(super) fn add(reviews: &mut HashMap<TaskId, ReviewData>) {
	let bizum = ReviewData {
		plan: Some(plan().into()),
		..ReviewData::default()
	};
	reviews.insert(BIZUM, bizum);
}

/// What there is to review in a task of the sample.
pub fn review(task: TaskId, now: SystemTime) -> Review {
	let mut reviews = crate::example::data(now).reviews;
	add(&mut reviews);
	review_of(reviews.remove(&task).unwrap_or_default())
}

/// What happened in the task of [`PDF`](super::PDF).
pub fn facts() -> Facts {
	facts_at(SystemTime::now())
}

/// The audit of the task of [`PDF`](super::PDF).
pub fn audit() -> Audit {
	facts().audit(&super::changes())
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
