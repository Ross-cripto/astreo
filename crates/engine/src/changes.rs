use std::{ops::Range, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::CodeText;

/// What a task changed in its project, file by file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
	pub files: Vec<Arc<FileChange>>,
}

impl Changes {
	pub fn read(&self) -> usize {
		self.files.iter().filter(|file| file.read).count()
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileChange {
	/// From the project's folder, with `/`.
	pub path: String,
	pub added: usize,
	pub removed: usize,
	/// The person ticked it as read, and it has not changed since.
	pub read: bool,
	/// Empty for a file that is not text, or while it is being read.
	#[serde(default)]
	pub rows: Vec<Row>,
	#[serde(default)]
	pub fate: Fate,
	/// Why there are no rows.
	#[serde(default)]
	pub unshown: Option<Unshown>,
	/// What it has now, as a number. The person ticks one version as read, and not those after it.
	#[serde(default)]
	pub version: u64,
}

/// What happened to a file as a whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
	#[default]
	Modified,
	Added,
	Removed,
	Renamed {
		from: String,
	},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unshown {
	Binary,
	TooLarge,
	/// There are so many new files that only their names are told.
	TooMany,
	/// A folder that is another repository.
	Repository,
	/// The computer does not let it be opened.
	Closed,
}

impl FileChange {
	/// Its folder, which ends with `/` or is empty, and its name.
	pub fn split_path(&self) -> (&str, &str) {
		self.path
			.split_at(self.path.rfind('/').map_or(0, |at| at + 1))
	}

	/// The number of each row in the file as it was and as it is. A fold has those of the first line
	/// that it hides.
	pub fn numbers(&self) -> Vec<Numbers> {
		let (mut lines_more, mut last) = (0, 0);
		let rows = self.rows.iter().map(|row| match row {
			Row::Line(line) => match line.change {
				LineChange::Same => {
					last = i64::from(line.number);
					Numbers::new(Some(last - lines_more), Some(last))
				}
				LineChange::Added => {
					last = i64::from(line.number);
					lines_more += 1;
					Numbers::new(None, Some(last))
				}
				LineChange::Removed => {
					lines_more -= 1;
					Numbers::new(Some(i64::from(line.number)), None)
				}
			},
			Row::Fold { count, .. } => {
				let first = last + 1;
				last += *count as i64;
				Numbers::new(Some(first - lines_more), Some(first))
			}
		});
		rows.collect()
	}
}

/// Where a row is in the file before and after the change. A line that is only in one has nothing in
/// the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
	pub old: Option<u32>,
	pub new: Option<u32>,
}

impl Numbers {
	fn new(old: Option<i64>, new: Option<i64>) -> Self {
		let number = |number: Option<i64>| number.and_then(|number| u32::try_from(number).ok());
		Self {
			old: number(old),
			new: number(new),
		}
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Row {
	Line(RowLine),
	/// Lines that are the same on both sides and are not shown. `inside` is what they belong to.
	Fold {
		count: usize,
		inside: String,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowLine {
	/// In the file as it is now or, for a removed line, as it was.
	pub number: u32,
	pub change: LineChange,
	pub code: CodeText,
	/// Which pieces of a changed line are the change, in bytes.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub words: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineChange {
	#[default]
	Same,
	Added,
	Removed,
}
