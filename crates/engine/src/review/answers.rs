//! What the agent says back to each note, which the person reads under its lines.

use std::{fs, path::Path, sync::Arc};

use serde::Deserialize;

use super::records;
use crate::{
	NoteId, TaskId,
	audit::{BadHandIn, handed_in},
	engine::State,
};

/// Its name in the private folder of the task. It is taken away once it is read.
pub(crate) const FILE: &str = "answers.json";
const MOST: usize = 50;
const LONGEST: usize = 600;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answers {
	answers: Vec<Answer>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
	note: i64,
	text: String,
}

impl Answers {
	fn read(json: &str) -> Result<Self, BadHandIn> {
		let read: Self =
			serde_json::from_str(json).map_err(|error| BadHandIn::Wrong(error.to_string()))?;
		if read.answers.len() > MOST {
			return Err(BadHandIn::Wrong(format!("it has more than {MOST} answers")));
		}
		for answer in &read.answers {
			let letters = answer.text.trim().chars().count();
			if letters == 0 || letters > LONGEST {
				return Err(BadHandIn::Wrong(format!(
					"the answer to note {} needs from 1 to {LONGEST} letters",
					answer.note
				)));
			}
		}
		Ok(read)
	}
}

pub(super) fn instructions(file: &Path) -> String {
	format!(
		r#"Answer each note in {file} too, before you end your turn: the person reads it right under their lines.

{{"answers": [{{"note": 1, "text": "..."}}]}}

The number is the one of the note. The text says what you did about it, or answers what it asks, in one or two sentences of at most {LONGEST} letters, in the language of the person. Then one short line is enough in the conversation."#,
		file = file.display(),
	)
}

impl State {
	/// Puts what the agent answered under the notes it has. One that was changed or removed
	/// meanwhile is not answered any more.
	pub(crate) fn take_answers(&mut self, task: TaskId, folder: &Path) -> Result<(), BadHandIn> {
		let read = Answers::read(&handed_in(folder, FILE)?)?;
		// If it stays, an old answer could go to a later note.
		fs::remove_file(folder.join(FILE)).map_err(|_| BadHandIn::Unreadable)?;
		self.load_review(task);
		let Some(review) = self.data.reviews.get_mut(&task) else {
			return Ok(());
		};
		let mut answered = Vec::new();
		for answer in read.answers {
			let id = NoteId(answer.note);
			let note = review.notes.iter_mut().find(|note| note.id == id);
			if let Some(note) = note.filter(|note| note.sent) {
				Arc::make_mut(note).answer = Some(answer.text.trim().to_owned());
				answered.push(note.clone());
			}
		}
		if answered.is_empty() {
			return Ok(());
		}
		for note in answered {
			self.save_review(task, |store| records::save_note(store.db(), task, &note));
		}
		self.tell_review(task);
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn what_is_answered_has_its_shape_and_its_limits() {
		let one = |text: &str| format!(r#"{{"answers": [{{"note": 1, "text": "{text}"}}]}}"#);
		assert!(Answers::read(&one("Done")).is_ok());
		let wrong = [
			one(" "),
			one(&"ñ".repeat(LONGEST + 1)),
			r#"{"answers": [{"note": 1, "text": "x", "approved": true}]}"#.into(),
			r#"{"answers": [], "more": 1}"#.into(),
		];
		for json in wrong {
			assert!(matches!(Answers::read(&json), Err(BadHandIn::Wrong(_))));
		}
	}
}
