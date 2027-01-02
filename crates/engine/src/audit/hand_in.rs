use std::{fs::File, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

use serde::{Deserialize, Serialize};

const LONGEST: u64 = 64 * 1024;
const MOST: usize = 12;

/// Something in a few words, and a little more about it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
	pub what: String,
	#[serde(default)]
	pub detail: String,
}

/// What only the agent can tell of its work. It writes it in a file with this shape.
///
/// None of it is believed: see [`Facts::audit`](super::Facts::audit).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandIn {
	/// What was asked, with the words of the person.
	#[serde(default)]
	pub asked: String,
	#[serde(default)]
	pub changed: Vec<FileNote>,
	#[serde(default)]
	pub decided: Vec<Note>,
	#[serde(default)]
	pub checked: Vec<Claim>,
	#[serde(default)]
	pub unchecked: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileNote {
	pub what: String,
	#[serde(default)]
	pub detail: String,
	pub file: String,
}

/// Something that the agent says it checked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
	pub what: String,
	#[serde(default)]
	pub detail: String,
	/// Commands it ran, and files and pages it opened.
	#[serde(default)]
	pub proof: Vec<String>,
}

/// Why what an agent handed in is not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadHandIn {
	Missing,
	/// A link, a folder or something else that is not a plain file.
	NotAFile,
	TooLong,
	Unreadable,
	Wrong(String),
}

impl BadHandIn {
	/// For the agent, which can write it again.
	pub fn for_agent(&self, file: &str) -> String {
		match self {
			Self::Missing => {
				format!("You have not written {file} yet. Write it and end your turn.")
			}
			Self::NotAFile => format!("{file} has to be a plain file. Write it again."),
			Self::TooLong => {
				format!("{file} is too long. Keep only what the person needs to know.")
			}
			Self::Unreadable => format!("{file} can't be read as text. Write it again in UTF-8."),
			Self::Wrong(what) => format!("{file} is not as it has to be: {what}. Correct it."),
		}
	}
}

/// Reads a file that an agent left in the private folder of its task. It could have put a link to
/// something else there, or a file with no end.
pub fn handed_in(folder: &Path, name: &str) -> Result<String, BadHandIn> {
	// It is looked at once it is open: until then the agent can change it for another thing.
	let file = File::options()
		.read(true)
		.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
		.open(folder.join(name))
		.map_err(|error| match error.raw_os_error() {
			Some(libc::ENOENT) => BadHandIn::Missing,
			Some(libc::ELOOP | libc::ENXIO) => BadHandIn::NotAFile,
			_ => BadHandIn::Unreadable,
		})?;
	if !file.metadata().is_ok_and(|about| about.is_file()) {
		return Err(BadHandIn::NotAFile);
	}
	let mut text = Vec::new();
	file.take(LONGEST + 1)
		.read_to_end(&mut text)
		.map_err(|_| BadHandIn::Unreadable)?;
	if text.len() as u64 > LONGEST {
		return Err(BadHandIn::TooLong);
	}
	String::from_utf8(text).map_err(|_| BadHandIn::Unreadable)
}

impl HandIn {
	/// Its name in the private folder of the task.
	pub const FILE: &str = "audit.json";

	pub fn read(json: &str) -> Result<Self, BadHandIn> {
		let mut read: Self =
			serde_json::from_str(json).map_err(|error| BadHandIn::Wrong(error.to_string()))?;
		let tidy = |what: &mut String, detail: &mut String| {
			*what = short(what, 60);
			*detail = short(detail, 120);
		};
		for note in read.decided.iter_mut().chain(&mut read.unchecked) {
			tidy(&mut note.what, &mut note.detail);
		}
		for note in &mut read.changed {
			tidy(&mut note.what, &mut note.detail);
		}
		for claim in &mut read.checked {
			tidy(&mut claim.what, &mut claim.detail);
			claim.proof.retain(|proof| !proof.trim().is_empty());
			claim.proof.truncate(MOST);
		}
		read.changed.retain(|note| !note.what.is_empty());
		read.decided.retain(|note| !note.what.is_empty());
		read.checked.retain(|claim| !claim.what.is_empty());
		read.unchecked.retain(|note| !note.what.is_empty());
		read.changed.truncate(MOST);
		read.decided.truncate(MOST);
		read.checked.truncate(MOST);
		read.unchecked.truncate(MOST);
		Ok(read)
	}

	/// What the agent is told at the start of a task.
	pub fn instructions(folder: &Path) -> String {
		format!(
			r#"When you finish, and again after each later change, write {file} for someone who does not read code, in the language of the person:

{{"asked": "...", "changed": [{{"what": "...", "detail": "...", "file": "src/..."}}], "decided": [{{"what": "...", "detail": "..."}}], "checked": [{{"what": "...", "detail": "...", "proof": ["..."]}}], "unchecked": [{{"what": "...", "detail": "..."}}]}}

- what is two or three words; detail is one short sentence. No praise, no jargon.
- asked: what the person asked, in their own words. You can leave words out, not add any.
- changed: what is different now, at most one for each file.
- decided: what you chose without asking, and why.
- checked: only what you tried yourself. proof has the exact commands of tests, types, lint or build that you ran, or the files and pages that you opened. Without one that ended well after your last change, it is shown as not checked. Do not list the test run alone: it is added by itself.
- unchecked: what you did not try, or could fail. Be honest: it is only shown to the person, and nothing is blocked by it. To take something out of here, check it and put it in checked with the same what."#,
			file = folder.join(Self::FILE).display(),
		)
	}
}

/// One line of at most `most` letters, cut at a word.
pub(crate) fn short(text: &str, most: usize) -> String {
	let text = text
		.split(|c: char| c.is_whitespace() || c.is_control())
		.filter(|word| !word.is_empty())
		.collect::<Vec<_>>()
		.join(" ");
	let Some((end, _)) = text.char_indices().nth(most) else {
		return text;
	};
	let cut = &text[..end];
	let cut = cut.rsplit_once(' ').map_or(cut, |(before, _)| before);
	format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}
