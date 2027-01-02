//! What a new project can begin with, as the person told it when it was made. It is kept until its
//! first task, and a folder that was added without a word has none.

use rusqlite::{OptionalExtension, params};

use crate::{ProjectId, StoreError, Update, engine::State, others::words::line, store::Store};

const MOST: usize = 3;
/// What is read in a line of the page.
const LONGEST: usize = 70;

/// What a model wrote, as it can be shown.
fn fit(steps: &[String]) -> Vec<String> {
	let mut fit: Vec<String> = Vec::new();
	for step in steps {
		let step = line(step, LONGEST);
		if !step.is_empty() && !fit.contains(&step) {
			fit.push(step);
		}
	}
	fit.truncate(MOST);
	fit
}

impl State {
	pub(crate) fn keep_first_steps(&mut self, project: ProjectId, steps: &[String]) {
		let steps = fit(steps);
		if steps.is_empty() {
			return;
		}
		// What is kept of it goes with its row.
		self.save();
		let Some(store) = &self.store else {
			return;
		};
		if let Err(error) = store.keep_first_steps(project, &steps) {
			self.tell(Update::Failed(error.into()));
		}
	}
}

impl Store {
	fn keep_first_steps(&self, project: ProjectId, steps: &[String]) -> Result<(), StoreError> {
		let steps = serde_json::to_string(steps).expect("plain data");
		self.db().execute(
			"INSERT OR REPLACE INTO first_steps (project, steps)
			SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
			params![project.0, steps],
		)?;
		Ok(())
	}

	/// None once it has had a task, and not even if that one is not there any more.
	pub(super) fn first_steps(
		&self,
		project: ProjectId,
		has_begun: bool,
	) -> Result<Vec<String>, StoreError> {
		if has_begun {
			let forget = "DELETE FROM first_steps WHERE project = ?1";
			self.db().execute(forget, [project.0])?;
			return Ok(Vec::new());
		}
		let kept: Option<String> = self
			.db()
			.query_row(
				"SELECT steps FROM first_steps WHERE project = ?1",
				[project.0],
				|row| row.get(0),
			)
			.optional()?;
		// One that can't be read is none: they are only ideas.
		Ok(kept
			.and_then(|kept| serde_json::from_str(&kept).ok())
			.unwrap_or_default())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_few_short_ones_are_kept() {
		let long = "x".repeat(200);
		let steps = [
			"  A first\nversion ",
			"",
			"A first version",
			&long,
			"Two",
			"Three",
		];
		let fit = fit(&steps.map(str::to_owned));
		assert_eq!(fit.len(), MOST);
		assert_eq!(fit[0], "A first version");
		assert_eq!(fit[1].chars().count(), LONGEST);
		assert_eq!(fit[2], "Two");
	}
}
