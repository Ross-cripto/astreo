use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{BotId, BotShape, SpecialistId, TaskId};

/// What the person wrote, with what they brought into it kept as what it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Kept", into = "Kept")]
pub struct Written(Vec<Part>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Part {
	Text(String),
	Brought(Brought),
}

/// Something brought into a message. What it holds is looked for when the message is sent.
///
/// Paths are from the folder of the project, with `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Brought {
	File {
		path: String,
	},
	/// From `first` to `last`, both in, counting from 1.
	Lines {
		path: String,
		first: u32,
		last: u32,
	},
	/// Something with a name in the code, such as a function, and its lines.
	Name {
		name: String,
		path: String,
		first: u32,
		last: u32,
	},
	/// All that the task changed.
	Changes,
	/// A picture of what the preview shows.
	Preview,
	/// The last that came out in the terminal.
	Terminal,
	Task {
		id: TaskId,
		title: String,
	},
	/// Somebody who is called to help. How they look is kept, because the message is still there when
	/// they are not.
	Bot {
		who: Who,
		name: String,
		purpose: String,
		shape: BotShape,
		color: u32,
	},
	/// A page, by its address, or words to look for.
	Web {
		what: String,
	},
	/// Something pasted or dropped, copied into Astreo's folder.
	Copy {
		path: PathBuf,
		name: String,
	},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
	/// A bot of the person.
	Bot(BotId),
	/// An agent for one job.
	Agent(SpecialistId),
}

impl Brought {
	/// What is of the task itself has none.
	pub fn name(&self) -> &str {
		match self {
			Self::File { path } | Self::Lines { path, .. } => {
				path.rsplit('/').next().unwrap_or(path)
			}
			Self::Name { name, .. } | Self::Bot { name, .. } | Self::Copy { name, .. } => name,
			Self::Task { title, .. } => title,
			Self::Web { what } => what,
			Self::Changes | Self::Preview | Self::Terminal => "",
		}
	}

	/// A name for it that says all it is, for whoever keeps only texts.
	pub fn id(&self) -> String {
		serde_json::to_string(self).unwrap_or_default()
	}

	/// What [`id`](Self::id) names.
	pub fn from_id(id: &str) -> Option<Self> {
		serde_json::from_str(id).ok()
	}
}

/// A message that is only text is kept as that text, which is also how they were kept before there
/// was anything to bring.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Kept {
	Text(String),
	Parts(Vec<Part>),
}

impl From<Kept> for Written {
	fn from(kept: Kept) -> Self {
		match kept {
			Kept::Text(text) => text.into(),
			Kept::Parts(parts) => Self::new(parts),
		}
	}
}

impl From<Written> for Kept {
	fn from(mut written: Written) -> Self {
		match &mut written.0[..] {
			[] => Self::Text(String::new()),
			[Part::Text(text)] => Self::Text(std::mem::take(text)),
			_ => Self::Parts(written.0),
		}
	}
}

impl From<String> for Written {
	fn from(text: String) -> Self {
		Self::new([Part::Text(text)])
	}
}

impl From<&str> for Written {
	fn from(text: &str) -> Self {
		text.to_owned().into()
	}
}

impl Written {
	pub fn new(parts: impl IntoIterator<Item = Part>) -> Self {
		let mut written = Self::default();
		for part in parts {
			match part {
				Part::Text(text) => written.push_str(&text),
				brought => written.0.push(brought),
			}
		}
		written
	}

	pub fn parts(&self) -> &[Part] {
		&self.0
	}

	/// What it says for another project, where its files are not: they stay as their paths.
	pub fn for_another_project(self) -> Self {
		Self::new(self.0.into_iter().map(|part| match part {
			Part::Brought(
				Brought::File { path } | Brought::Lines { path, .. } | Brought::Name { path, .. },
			) => Part::Text(path),
			part => part,
		}))
	}

	/// What it says with what was brought by its name, for where there is only text.
	pub fn plain(&self) -> String {
		let parts = self.0.iter().map(|part| match part {
			Part::Text(text) => text,
			Part::Brought(brought) => brought.name(),
		});
		parts.collect()
	}

	/// What it says, when nothing was brought into it.
	pub fn as_text(&self) -> Option<&str> {
		match &self.0[..] {
			[] => Some(""),
			[Part::Text(text)] => Some(text),
			_ => None,
		}
	}

	/// The same without the space around it.
	pub fn trimmed(mut self) -> Self {
		if let Some(Part::Text(first)) = self.0.first_mut() {
			*first = first.trim_start().to_owned();
		}
		if let Some(Part::Text(last)) = self.0.last_mut() {
			last.truncate(last.trim_end().len());
		}
		self.0
			.retain(|part| !matches!(part, Part::Text(text) if text.is_empty()));
		self
	}

	pub fn has_brought(&self) -> bool {
		self.0.iter().any(|part| matches!(part, Part::Brought(_)))
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}

	pub fn push_str(&mut self, text: &str) {
		if text.is_empty() {
			return;
		}
		match self.0.last_mut() {
			Some(Part::Text(last)) => last.push_str(text),
			_ => self.0.push(Part::Text(text.to_owned())),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::Entry;

	fn read_back(entry: &Entry) -> (String, Entry) {
		let kept = serde_json::to_string(entry).unwrap();
		let back = serde_json::from_str(&kept).unwrap();
		(kept, back)
	}

	#[test]
	fn a_message_of_only_text_is_kept_as_it_always_was() {
		let entry = Entry::Person {
			text: "hello".into(),
		};
		let (kept, back) = read_back(&entry);
		assert_eq!(kept, r#"{"person":{"text":"hello"}}"#);
		assert_eq!(back, entry);
	}

	#[test]
	fn what_was_brought_comes_back_as_what_it_is() {
		let text = Written::new([
			Part::Brought(Brought::Changes),
			Part::Text(" and ".into()),
			Part::Text("changes".into()),
			Part::Brought(Brought::Lines {
				path: "src/a.css".into(),
				first: 40,
				last: 58,
			}),
		]);
		assert_eq!(text.parts().len(), 3);
		let entry = Entry::Person { text };
		assert_eq!(read_back(&entry).1, entry);
	}

	#[test]
	fn spaces_around_a_message_go_and_those_next_to_what_was_brought_stay() {
		let brought = || Part::Brought(Brought::Terminal);
		let text = |text: &str| Part::Text(text.into());
		let written = Written::new([text("  see "), brought(), text(" \n")]).trimmed();
		assert_eq!(written.parts(), [text("see "), brought()]);
		assert!(Written::from(" \n ").trimmed().is_empty());
	}
}
