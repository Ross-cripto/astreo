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
