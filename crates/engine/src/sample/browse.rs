//! What is answered when someone looks at the code of `recetario`, which is in no disk.

use std::{collections::HashMap, sync::Arc, time::SystemTime};

use super::{BRANCH, OPEN, PDF, bars, blame, changes, history, marks, tree};
use crate::{
	LineChange, ProjectId, Row, TaskId,
	browse::{
		Author, CodeCommand, CodeFile, CodeFiles, CodeOf, CodeUpdate, CommitList, FileBlame,
		FileContent, Mark, Signed, Written,
	},
	project::{Encoding, Error},
};

#[derive(Clone, Debug)]
pub struct DrawnCode {
	files: Arc<CodeFiles>,
	file: Arc<CodeFile>,
	blame: Arc<FileBlame>,
	list: Arc<CommitList>,
}

pub(super) fn code(now: SystemTime) -> HashMap<CodeOf, DrawnCode> {
	let drawn = DrawnCode::new(now);
	HashMap::from([
		(CodeOf::Project(ProjectId(1)), drawn.clone()),
		(CodeOf::Task(PDF), drawn),
	])
}

impl DrawnCode {
	fn new(now: SystemTime) -> Self {
		let marks = marks().into_iter().map(|(path, change)| {
			let mark = match change {
				LineChange::Added => Mark::New,
				_ => Mark::Changed,
			};
			(path.to_owned(), mark)
		});
		let files = CodeFiles {
			branch: Some(BRANCH.into()),
			branches: [BRANCH, "main", "lista-de-la-compra"]
				.map(str::to_owned)
				.into(),
			git: true,
			tree: Arc::new(tree()),
			marks: marks.collect(),
		};
		let bars = bars().into_iter();
		let file = CodeFile {
			path: OPEN[0].into(),
			content: Ok(FileContent::Text {
				lines: super::code().into(),
				encoding: Encoding::Utf8,
			}),
			rows: rows(),
			bars: bars
				.map(|(line, is_new)| (line, if is_new { Mark::New } else { Mark::Changed }))
				.collect(),
		};
		let (page, tasks) = history(now);
		// A task that is not in the list any more is known by its title only.
		let author = |id: &str| match tasks.get(id) {
			Some((title, agent)) => Author {
				name: "Ana".into(),
				is_person: false,
				agent: Some(*agent),
				task: Some((
					if *title == PDF_TITLE { PDF } else { GONE },
					(*title).into(),
				)),
			},
			None => Author {
				name: "Ana".into(),
				is_person: true,
				..Author::default()
			},
		};
		let commits = page.commits.iter().map(|commit| {
			Arc::new(Signed {
				by: author(&commit.id),
				commit: commit.clone(),
			})
		});
		let list = CommitList {
			branch: Some(BRANCH.into()),
			commits: commits.collect(),
			more: false,
		};
		let blame = blame(now);
		let parts = blame.commits.iter().map(|commit| {
			Arc::new(Written {
				commit: commit.id.clone(),
				summary: commit.summary.clone(),
				when: commit.when,
				by: author(&commit.id),
			})
		});
		Self {
			files: Arc::new(files),
			file: Arc::new(file),
			blame: Arc::new(FileBlame {
				parts: parts.collect(),
				lines: blame.lines,
			}),
			list: Arc::new(list),
		}
	}

	pub(crate) fn answer(&self, command: &CodeCommand) -> Option<CodeUpdate> {
		Some(match command {
			CodeCommand::Open { .. } => CodeUpdate::Files(Ok(self.files.clone())),
			CodeCommand::File { path } => CodeUpdate::File(self.file(path)),
			CodeCommand::Blame { path } => CodeUpdate::Blame {
				path: path.clone(),
				blame: if *path == self.file.path {
					Ok(self.blame.clone())
				} else {
					Err(Error::NotFound)
				},
			},
			CodeCommand::History => CodeUpdate::History(Ok(self.list.clone())),
			CodeCommand::Commit { commit } => {
				let mut commits = self.list.commits.iter();
				let found = commits.find(|signed| signed.commit.id == *commit);
				CodeUpdate::Commit {
					commit: commit.clone(),
					found: found.cloned().ok_or(Error::NotFound),
				}
			}
			CodeCommand::CommitFile { commit, path } => CodeUpdate::CommitFile {
				commit: commit.clone(),
				file: self.file(path),
			},
			CodeCommand::MoreHistory | CodeCommand::Close => return None,
		})
	}

	/// Of the other files only what changed is drawn.
	fn file(&self, path: &str) -> Arc<CodeFile> {
		if path == self.file.path {
			return self.file.clone();
		}
		let changes = changes();
		let known = changes.files.iter().find(|file| file.path == path);
		Arc::new(CodeFile {
			rows: known.map_or_else(Vec::new, |file| file.rows.clone()),
			..CodeFile::failed(path, Error::NotFound)
		})
	}
}

const PDF_TITLE: &str = "Exportar recetas a PDF";
const GONE: TaskId = TaskId(0);

/// What the last commit did to `Pasos.tsx`.
fn rows() -> Vec<Row> {
	serde_json::from_str(include_str!("pasos-rows.json")).expect("the sample is valid")
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::browse::bars;

	#[test]
	fn the_bars_of_the_drawing_come_from_its_rows() {
		let drawn = DrawnCode::new(SystemTime::now());
		assert_eq!(bars(&drawn.file.rows), drawn.file.bars);
		let fold = drawn.file.rows.len() - 1;
		let behind = drawn.file.behind(&drawn.file.rows, fold);
		assert_eq!(behind.len(), 16);
		assert!(matches!(&behind[0], Row::Line(line) if line.number == 24));
	}
}
