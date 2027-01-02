//! What the card of «Hoy» has besides its words: the tasks it is about and a button that opens the
//! conversation where there is something to see. A bot says both and the engine checks them.

use std::sync::Arc;

use super::{Brings, Piece};
use crate::{TaskId, engine::State};

const MOST_TASKS: usize = 5;
const MOST_WORDS: usize = 4;
const LONGEST_BUTTON: usize = 32;

/// As the bot said it. Which tasks it may see is checked where it says them.
#[derive(Clone, Debug, Default)]
pub(super) struct About {
	pub tasks: Vec<TaskId>,
	pub see: Option<String>,
}

impl State {
	pub(super) fn with_about(
		&self,
		mut brings: Brings,
		about: About,
		pieces: &[Arc<Piece>],
	) -> Brings {
		for task in about.tasks {
			if brings.tasks.len() < MOST_TASKS
				&& !brings.tasks.contains(&task)
				&& self.data.world.task(task).is_some()
			{
				brings.tasks.push(task);
			}
		}
		// A button to see what isn't there would take to nothing.
		let something = pieces.iter().any(|piece| {
			matches!(
				**piece,
				Piece::Finding(_) | Piece::Rows(_) | Piece::Chart(_) | Piece::Pictures { .. }
			)
		});
		if let Some(see) = about.see.filter(|_| something) {
			let words: Vec<_> = see.split_whitespace().take(MOST_WORDS).collect();
			let see: String = words.join(" ").chars().take(LONGEST_BUTTON).collect();
			brings.see = Some(see).filter(|see| !see.is_empty()).or(brings.see);
		}
		brings
	}
}
