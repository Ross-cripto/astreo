//! What the agent gets when the person sends their notes.

use std::{fmt::Write, path::Path, sync::Arc};

use super::{Note, NoteSent, Standing, answers};
use crate::Changes;

/// The notes as they are read: file by file as the changes show them, from the first line to the last.
pub(super) fn in_order(notes: &mut [Arc<Note>], changes: Option<&Changes>) {
	let place = |path: &str| {
		let files = changes.map_or(&[][..], |changes| &changes.files);
		files
			.iter()
			.position(|file| file.path == path)
			.unwrap_or(files.len())
	};
	notes.sort_by_cached_key(|note| (place(&note.path), note.path.clone(), note.span(), note.id));
}

/// `answered_in` is the file for the answers, when there is an agent that can write it.
pub(super) fn message(notes: &[Arc<Note>], answered_in: Option<&Path>) -> String {
	let mut message = match notes.len() {
		1 => "The person read your changes and left a note. It says the file and the lines, with the \
		      code it is about. Attend to it, and answer if it asks something."
			.to_owned(),
		count => format!(
			"The person read your changes and left {count} notes. Each one says the file and the lines, \
			 with the code it is about. Attend to all of them, and answer the ones that ask something."
		),
	};
	for note in notes {
		let (first, last) = note.span();
		let removed = note.lines.iter().any(|line| line.removed);
		let what = match (note.lines.iter().all(|line| line.removed), first == last) {
			(true, true) => format!("removed line {first}"),
			(true, false) => format!("removed lines {first}-{last}"),
			(false, true) => format!("line {first}"),
			(false, false) => format!("lines {first}-{last}"),
		};
		let gone = if note.standing == Standing::Gone {
			" (the code has changed since)"
		} else {
			""
		};
		let code: Vec<String> = note
			.lines
			.iter()
			.map(|line| match (removed, line.removed) {
				(false, _) => line.code.clone(),
				(true, true) => format!("-{}", line.code),
				(true, false) => format!(" {}", line.code),
			})
			.collect();
		let code = code.join("\n");
		let fence = "`".repeat(longest_run(&code, '`').max(2) + 1);
		let language = if removed {
			"diff"
		} else {
			extension(&note.path)
		};
		let path = note.path.replace(char::is_control, "\u{fffd}");
		let text = note.text.trim();
		let number = note.id.0;
		write!(
			message,
			"\n\n## Note {number}: {path}, {what}{gone}\n\n{fence}{language}\n{code}\n{fence}\n\n"
		)
		.expect("a string takes all that is written");
		for before in &note.earlier {
			let (said, answered) = (before.said.trim(), before.answered.trim());
			write!(
				message,
				"Before, about these lines, the person said: {said:?} and you answered: {answered:?}\n\n"
			)
			.expect("a string takes all that is written");
		}
		message.push_str(text);
	}
	if let Some(file) = answered_in {
		write!(message, "\n\n{}", answers::instructions(file))
			.expect("a string takes all that is written");
	}
	message
}

pub(super) fn sent(note: &Note) -> NoteSent {
	NoteSent {
		path: note.path.clone(),
		lines: note.span(),
		text: note.text.trim().to_owned(),
	}
}

fn longest_run(text: &str, of: char) -> usize {
	text.split(|c| c != of).map(str::len).max().unwrap_or(0)
}

fn extension(path: &str) -> &str {
	let name = path.rsplit('/').next().unwrap_or(path);
	name.rsplit_once('.')
		.map(|(_, extension)| extension)
		.filter(|extension| extension.len() <= 12 && extension.chars().all(char::is_alphanumeric))
		.unwrap_or_default()
}
