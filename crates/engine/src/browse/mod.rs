//! Looking at the code and the history of a project, or of the copy where a task works.
//!
//! Nothing here writes. What is asked is read outside the engine's thread, one thing of each kind at
//! a time: what the person asks last is what they see, and the answers before it are dropped.

mod commits;
mod files;
mod kept;
mod place;
mod state;

#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

#[cfg(all(test, feature = "sample"))]
pub(crate) use files::bars;
pub(crate) use place::main_branch;
pub(crate) use state::Browsing;

use crate::{
	Agent, CodeText, LineChange, ProjectId, Row, RowLine, TaskId,
	project::{Commit, Encoding, Error, Tree},
};

/// Whose code is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodeOf {
	Project(ProjectId),
	/// The files where a task works: its copy, if it has one.
	Task(TaskId),
}

/// What is asked about some code. Each answer is a [`CodeUpdate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeCommand {
	/// Its files, as the folder has them now or as a branch does. To be asked again when they may be
	/// others: it has to come before all the rest.
	Open {
		branch: Option<String>,
	},
	File {
		path: String,
	},
	/// Who wrote each line of a file.
	Blame {
		path: String,
	},
	/// The last commits of the branch that is open.
	History,
	/// Those before the last one that was told.
	MoreHistory,
	/// A commit that may not be among those told.
	Commit {
		commit: String,
	},
	/// What a commit did to a file, by its path in the repository.
	CommitFile {
		commit: String,
		path: String,
	},
	/// Nobody looks at it any more.
	Close,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum CodeUpdate {
	Files(Result<Arc<CodeFiles>, Error>),
	File(Arc<CodeFile>),
	Blame {
		path: String,
		blame: Result<Arc<FileBlame>, Error>,
	},
	History(Result<Arc<CommitList>, Error>),
	Commit {
		commit: String,
		found: Result<Arc<Signed>, Error>,
	},
	CommitFile {
		commit: String,
		file: Arc<CodeFile>,
	},
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodeFiles {
	/// The one whose files these are. None on no branch, or without git.
	pub branch: Option<String>,
	/// The one used last first.
	pub branches: Vec<String>,
	/// Without it there are no branches, marks or history.
	pub git: bool,
	pub tree: Arc<Tree>,
	/// What is not as in the branch it comes from, or as in the last commit of the main one.
	pub marks: BTreeMap<String, Mark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
	New,
	Changed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeFile {
	pub path: String,
	pub content: Result<FileContent, Error>,
	/// What changed, with the lines that did not folded. Empty when nothing did.
	pub rows: Vec<Row>,
	/// The lines that are new or other, by their number, in order. A new file has none: all are.
	pub bars: Vec<(u32, Mark)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FileContent {
	Text {
		lines: Arc<[CodeText]>,
		encoding: Encoding,
	},
	/// As it is in the file: nobody has looked whether it is whole.
	Image(Arc<[u8]>),
	Binary {
		size: u64,
	},
	TooBig {
		size: u64,
	},
	Link {
		target: String,
	},
	/// Another repository inside this one.
	Submodule,
}

impl CodeFile {
	pub(crate) fn failed(path: &str, error: Error) -> Self {
		Self {
			path: path.to_owned(),
			content: Err(error),
			rows: Vec::new(),
			bars: Vec::new(),
		}
	}

	pub fn lines(&self) -> &[CodeText] {
		match &self.content {
			Ok(FileContent::Text { lines, .. }) => lines,
			_ => &[],
		}
	}

	/// The lines behind a fold of `rows`, which can have others already open.
	pub fn behind(&self, rows: &[Row], fold: usize) -> Vec<Row> {
		let Some(Row::Fold { count, .. }) = rows.get(fold) else {
			return Vec::new();
		};
		let before: usize = rows[..fold]
			.iter()
			.map(|row| match row {
				Row::Fold { count, .. } => *count,
				Row::Line(line) => usize::from(line.change != LineChange::Removed),
			})
			.sum();
		let lines = self.lines().iter().enumerate().skip(before).take(*count);
		lines
			.map(|(at, code)| {
				Row::Line(RowLine {
					number: at as u32 + 1,
					change: LineChange::Same,
					code: code.clone(),
					words: Vec::new(),
				})
			})
			.collect()
	}
}

/// Who made a commit, as far as it can be known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
	pub name: String,
	/// It signs as the person of this computer does.
	pub is_person: bool,
	pub agent: Option<Agent>,
	/// The task it was made in, and its title.
	pub task: Option<(TaskId, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileBlame {
	pub parts: Vec<Arc<Written>>,
	/// One for each line: its place in `parts`, or none for a line that is in no commit.
	pub lines: Vec<Option<u32>>,
}

/// A commit that wrote some lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
	pub commit: String,
	pub summary: String,
	pub when: SystemTime,
	pub by: Author,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommitList {
	pub branch: Option<String>,
	/// The newest first.
	pub commits: Vec<Arc<Signed>>,
	/// There are others before them.
	pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signed {
	pub commit: Arc<Commit>,
	pub by: Author,
}
