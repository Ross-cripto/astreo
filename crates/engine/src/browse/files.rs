//! The files of a place and what each one has.

use std::{collections::BTreeMap, sync::Arc};

use super::{CodeFile, CodeFiles, FileContent, Mark, place::Place};
use crate::{
	CodeText, LineChange, Row,
	git::compare::{Side, Text, compare},
	project::{Commit, Content, Encoding, Error, Tree, branches, cli::git, read_file},
	syntax::{Pieces, Syntax, line_without_end},
};

/// A text larger than this is told before its colours, which take longer than reading it.
const LARGE: usize = 128 * 1024;

/// The files and which of them are in no commit yet.
pub(super) fn list(place: &Place) -> Result<(CodeFiles, Vec<Box<str>>), Error> {
	let (tree, new) = match (&place.top, &place.commit) {
		(None, _) => (Tree::walk(&place.folder)?, Vec::new()),
		(_, Some(commit)) => (Tree::read(&place.folder, Some(commit))?, Vec::new()),
		(_, None) => Tree::present(&place.folder)?,
	};
	let files = CodeFiles {
		branch: place.branch.clone(),
		branches: match place.top {
			Some(_) => branches(&place.folder)?,
			None => Vec::new(),
		},
		git: place.top.is_some(),
		tree: Arc::new(tree),
		marks: BTreeMap::new(),
	};
	Ok((files, new))
}

/// What is not as it was in the base.
pub(super) fn marks(place: &Place, new: Vec<Box<str>>) -> Result<BTreeMap<String, Mark>, Error> {
	let mut marks: BTreeMap<String, Mark> = new
		.into_iter()
		.map(|path| (path.into(), Mark::New))
		.collect();
	let Some(base) = &place.base else {
		return Ok(marks);
	};
	let mut args = match &place.commit {
		Some(_) => vec!["diff-tree", "-r"],
		None => vec!["diff"],
	};
	args.extend([
		"-z",
		"--name-status",
		"--no-renames",
		"--no-ext-diff",
		"--no-textconv",
		// What changed inside of another repository is for that one to say.
		"--ignore-submodules=dirty",
		"--relative",
		base,
	]);
	args.extend(place.commit.as_deref());
	args.push("--");
	let said = git(&place.folder, &args)?;
	let mut words = said.split(|byte| *byte == 0);
	while let (Some(status), Some(path)) = (words.next(), words.next()) {
		let (Ok(path), Some(status)) = (str::from_utf8(path), status.first()) else {
			continue;
		};
		match status {
			b'A' => marks.insert(path.to_owned(), Mark::New),
			b'D' => None,
			_ => marks.insert(path.to_owned(), Mark::Changed),
		};
	}
	Ok(marks)
}

/// A file of the place. `tell` gets it without colours first when it is large.
pub(super) fn read(place: &Place, path: &str, tell: impl FnOnce(CodeFile)) -> CodeFile {
	let now = read_file(&place.folder, place.commit.as_deref(), path);
	let before = match &place.base {
		// Without a change there is nothing to compare, but for the disk that is for us to find out.
		Some(base) => read_file(&place.folder, Some(base), path).ok(),
		None => None,
	};
	let in_git = place.top.is_some();
	compared(path, before, now, in_git, tell)
}

/// What a commit did to a file.
pub(super) fn of_commit(
	place: &Place,
	commit: &Commit,
	path: &str,
	tell: impl FnOnce(CodeFile),
) -> CodeFile {
	// A commit names its files from the top of the repository, not from the project.
	let top = place.top.as_ref().unwrap_or(&place.folder);
	let now = read_file(top, Some(&commit.id), path);
	let from = commit.files.iter().find(|file| file.path == path);
	let from = from.and_then(|file| file.from.as_deref()).unwrap_or(path);
	let parent = commit.parents.first();
	let before = parent.and_then(|parent| read_file(top, Some(parent), from).ok());
	compared(path, before, now, true, tell)
}

fn compared(
	path: &str,
	before: Option<Content>,
	now: Result<Content, Error>,
	in_git: bool,
	tell: impl FnOnce(CodeFile),
) -> CodeFile {
	let (now, encoding) = match now {
		Ok(Content::Text { text, encoding }) => (Some(text), encoding),
		// It was there and it is not: all it had is the change.
		Err(Error::NotFound) if matches!(before, Some(Content::Text { .. })) => {
			(None, Encoding::default())
		}
		now => {
			return CodeFile {
				path: path.to_owned(),
				content: now.map(shown),
				rows: Vec::new(),
				bars: Vec::new(),
			};
		}
	};
	let content = |lines: Option<Vec<CodeText>>| match lines {
		Some(lines) => Ok(FileContent::Text {
			lines: lines.into(),
			encoding,
		}),
		None => Err(Error::NotFound),
	};
	if let Some(text) = now.as_ref().filter(|text| text.len() > LARGE) {
		tell(CodeFile {
			path: path.to_owned(),
			content: content(Some(lines(text, None))),
			rows: Vec::new(),
			bars: Vec::new(),
		});
	}
	let side = |text: &str| Side {
		syntax: Syntax::of_file(path, text, None),
		text: Text::new(text.to_owned()),
	};
	let new = now.as_deref().map(side).unwrap_or_default();
	let content = content(now.map(|text| lines(&text, new.syntax.as_ref())));
	let (rows, bars) = match before {
		_ if !in_git => (Vec::new(), Vec::new()),
		Some(Content::Text { text, .. }) if *text == *new.text.text => (Vec::new(), Vec::new()),
		Some(Content::Text { text, .. }) => {
			let rows = compare(&side(&text), &new, &[]).rows;
			let bars = bars(&rows);
			(rows, bars)
		}
		_ => (compare(&Side::default(), &new, &[]).rows, Vec::new()),
	};
	CodeFile {
		path: path.to_owned(),
		content,
		rows: without_calm(rows),
		bars,
	}
}

/// Two texts can differ only in how their lines end, and then there is nothing to show.
fn without_calm(rows: Vec<Row>) -> Vec<Row> {
	let changes = rows
		.iter()
		.any(|row| matches!(row, Row::Line(line) if line.change != LineChange::Same));
	if changes { rows } else { Vec::new() }
}

fn shown(content: Content) -> FileContent {
	match content {
		Content::Text { text, encoding } => FileContent::Text {
			lines: lines(&text, None).into(),
			encoding,
		},
		Content::Image { bytes } => FileContent::Image(bytes),
		Content::Binary { size } => FileContent::Binary { size },
		Content::TooBig { size } => FileContent::TooBig { size },
		Content::Link { target } => FileContent::Link { target },
		Content::Submodule => FileContent::Submodule,
	}
}

fn lines(text: &str, syntax: Option<&Syntax>) -> Vec<CodeText> {
	let pieces = syntax.map_or_else(Vec::new, |syntax| syntax.pieces(text, 0..text.len()));
	let mut pieces = Pieces::new(&pieces);
	let mut start = 0;
	text.split_inclusive('\n')
		.map(|line| {
			let code = pieces.line(text, start..start + line_without_end(line).len());
			start += line.len();
			code
		})
		.collect()
}

/// Which lines are new and which were other before. In a block where more lines came in than went
/// out, those that were other have some of their words marked.
pub(crate) fn bars(rows: &[Row]) -> Vec<(u32, Mark)> {
	let change = |row: &Row| match row {
		Row::Line(line) => line.change,
		Row::Fold { .. } => LineChange::Same,
	};
	let mut bars = Vec::new();
	let blocks = rows.chunk_by(|one, next| {
		(change(one) == LineChange::Same) == (change(next) == LineChange::Same)
	});
	for block in blocks {
		let of = |wanted| block.iter().filter(move |row| change(row) == wanted);
		let (added, removed) = (
			of(LineChange::Added).count(),
			of(LineChange::Removed).count(),
		);
		for row in of(LineChange::Added) {
			if let Row::Line(line) = row {
				let was_other = !line.words.is_empty() || added <= removed;
				let mark = if was_other { Mark::Changed } else { Mark::New };
				bars.push((line.number, mark));
			}
		}
	}
	bars
}
