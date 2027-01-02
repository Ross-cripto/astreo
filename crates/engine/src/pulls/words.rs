//! The title and the text of a pull request, written from what the task did. No model is asked.

use std::path::Path;

use crate::{
	Conversation, Entry,
	audit::{HandIn, Note, handed_in, short},
	limits,
	reach::{Found, hand},
};

/// Where the agent leaves what it would tell the people of a project of others.
pub(crate) const FOR_OTHERS: &str = "pull.md";

const TITLE: usize = 72;
const BODY: usize = 4000;

pub(super) struct Written {
	pub title: String,
	pub body: String,
}

/// `private` is the folder of the task, where an agent leaves what it hands in.
pub(super) fn write(
	title: &str,
	conversation: &Conversation,
	private: &Path,
	copy: &Path,
) -> Written {
	let handed = handed_in(private, HandIn::FILE)
		.ok()
		.and_then(|json| HandIn::read(&json).ok());
	let mut body = match &handed {
		Some(handed) if !handed.changed.is_empty() => of_hand_in(handed),
		_ => said_last(conversation),
	};
	if body.is_empty() {
		body = asked_first(conversation);
	}
	Written {
		title: publishable(&short(title, TITLE), copy),
		body: publishable(&short_text(&body, BODY), copy),
	}
}

/// How its agent is told of that.
pub(crate) fn how_to_tell_others(private: &Path) -> String {
	format!(
		"Before you end, write in {} what you would tell the people of the project: first a line \
		 `# Title`, which says what changes as their commits say it, and under it why, what you did and \
		 how you checked it. In their language, in the form that they ask for, short, and only what you \
		 know is true. If your work is already with them and they said something, write under the title \
		 only what to answer, or nothing if there is nothing to answer. The person reads it and changes it \
		 before it is sent.",
		private.join(FOR_OTHERS).display()
	)
}

/// What its agent would tell them, if it left it. It may have no title.
pub(super) fn for_others(private: &Path, copy: &Path) -> Option<Written> {
	let told = handed_in(private, FOR_OTHERS).ok()?;
	let told = publishable(told.trim(), copy);
	let told = told.trim();
	let (first, rest) = told.split_once('\n').unwrap_or((told, ""));
	let (title, body) = match first.strip_prefix("# ") {
		Some(title) => (short(title, TITLE), rest),
		None => (String::new(), told),
	};
	(!told.is_empty()).then(|| Written {
		title,
		body: body.trim().to_owned(),
	})
}

fn of_hand_in(handed: &HandIn) -> String {
	let line = |what: &str, detail: &str| match detail {
		"" => format!("- {what}"),
		detail => format!("- {what}: {detail}"),
	};
	let notes = |notes: &[Note], mark: &str| {
		notes
			.iter()
			.map(|note| line(&format!("{mark}{}", note.what), &note.detail))
			.collect::<Vec<_>>()
	};
	let changed = handed
		.changed
		.iter()
		.map(|note| format!("{} (`{}`)", line(&note.what, &note.detail), note.file))
		.collect();
	// What nobody checked is a box that is left to tick.
	[
		changed,
		notes(&handed.decided, ""),
		notes(&handed.unchecked, "[ ] "),
	]
	.into_iter()
	.filter(|part: &Vec<String>| !part.is_empty())
	.map(|part| part.join("\n"))
	.collect::<Vec<_>>()
	.join("\n\n")
}

fn said_last(conversation: &Conversation) -> String {
	let said = conversation
		.entries
		.iter()
		.rev()
		.find_map(|entry| match &**entry {
			Entry::Agent { text } if !text.trim().is_empty() => Some(text.trim().to_owned()),
			_ => None,
		});
	said.unwrap_or_default()
}

fn asked_first(conversation: &Conversation) -> String {
	let asked = conversation
		.entries
		.iter()
		.find_map(|entry| match &**entry {
			Entry::Person { text } => Some(hand(text, |_| Found::Named).text.trim().to_owned()),
			_ => None,
		});
	asked.unwrap_or_default()
}

/// Lines are kept, unlike with [`short`].
fn short_text(text: &str, most: usize) -> String {
	match text.char_indices().nth(most) {
		Some((end, _)) => format!("{}…", &text[..end]),
		None => text.to_owned(),
	}
}

/// What leaves the computer: without keys, without the folders of the person, and without
/// calling anybody by their handle.
fn publishable(text: &str, copy: &Path) -> String {
	let mut text = text.replace(&format!("{}/", copy.display()), "");
	text = text.replace(&copy.display().to_string(), ".");
	if let Some(home) = std::env::var_os("HOME").filter(|home| home.len() > 1) {
		text = text.replace(&*home.to_string_lossy(), "~");
	}
	let lines = text.lines().filter(|line| limits::secrets(line).is_empty());
	lines.map(quiet).collect::<Vec<_>>().join("\n")
}

/// GitHub notifies whoever is written with an `@`, unless it is code.
fn quiet(line: &str) -> String {
	let mut code = false;
	let mut quiet = String::with_capacity(line.len());
	let mut mention = false;
	let mut before = ' ';
	for letter in line.chars() {
		let part = letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '/');
		if mention && !part {
			quiet.push('`');
			mention = false;
		}
		if letter == '`' {
			code = !code;
		}
		if letter == '@' && !code && !before.is_alphanumeric() {
			quiet.push('`');
			mention = true;
		}
		quiet.push(letter);
		before = letter;
	}
	if mention {
		quiet.push('`');
	}
	quiet
}

#[cfg(test)]
mod tests {
	use std::{fs, sync::Arc};

	use super::*;

	fn conversation(entries: Vec<Entry>) -> Conversation {
		Conversation {
			entries: entries.into_iter().map(Arc::new).collect(),
			..Conversation::default()
		}
	}

	#[test]
	fn what_leaves_the_computer_has_no_keys_folders_or_mentions() {
		let talk = conversation(vec![
			Entry::Person {
				text: "Add the export".into(),
			},
			Entry::Agent {
				text: "Changed /work/copy/src/a.rs.\nThe key is ghp_a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6\nAsk @maria about `@types/node`, not a@b.com".into(),
			},
		]);
		let folder = tempfile::tempdir().unwrap();
		let written = write("Export", &talk, folder.path(), Path::new("/work/copy"));
		assert_eq!(
			written.body,
			"Changed src/a.rs.\nAsk `@maria` about `@types/node`, not a@b.com"
		);
	}

	#[test]
	fn what_the_agent_handed_in_comes_before_what_it_said() {
		let folder = tempfile::tempdir().unwrap();
		fs::write(
			folder.path().join(HandIn::FILE),
			r#"{"changed":[{"what":"Export","detail":"to PDF","file":"a.rs"}],"unchecked":[{"what":"On a phone"}]}"#,
		)
		.unwrap();
		let talk = conversation(vec![Entry::Agent {
			text: "Done".into(),
		}]);
		let written = write("Export", &talk, folder.path(), Path::new("/work/copy"));
		assert_eq!(
			written.body,
			"- Export: to PDF (`a.rs`)\n\n- [ ] On a phone"
		);
	}
}
