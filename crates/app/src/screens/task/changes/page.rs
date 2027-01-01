//! What goes in the page of the changes, row by row, from top to bottom.

use std::{ops::Range, sync::Arc};

use astreo_engine::{Changes, FileChange, LineChange, Note, NoteId, Question, Row, Standing};
use gpui::ListState;

/// A row of the page. Only the rows in sight are built, so a change of any size costs the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
	Head {
		file: usize,
	},
	Space {
		height: u8,
	},
	/// The room under the last file, so that it can also be the one on top.
	End,
	/// What there is to say of a file besides its lines.
	Told {
		file: usize,
	},
	Row {
		file: usize,
		row: usize,
	},
	/// A row of two columns. At least one of them has a line.
	Pair {
		file: usize,
		before: Option<usize>,
		now: Option<usize>,
	},
	Question {
		file: usize,
	},
	Note {
		file: Option<usize>,
		note: NoteId,
		before: bool,
	},
	/// The note that is being written.
	Draft {
		file: Option<usize>,
		before: bool,
	},
}

impl Item {
	pub fn file(self) -> Option<usize> {
		match self {
			Self::Head { file }
			| Self::Told { file }
			| Self::Row { file, .. }
			| Self::Pair { file, .. }
			| Self::Question { file } => Some(file),
			Self::Note { file, .. } | Self::Draft { file, .. } => file,
			Self::Space { .. } | Self::End => None,
		}
	}

	/// The rows of its file that it shows, from left to right.
	pub fn rows(self) -> impl Iterator<Item = usize> {
		let (first, second) = match self {
			Self::Row { row, .. } => (Some(row), None),
			Self::Pair { before, now, .. } if before == now => (now, None),
			Self::Pair { before, now, .. } => (before, now),
			_ => (None, None),
		};
		first.into_iter().chain(second)
	}
}

pub struct Page<'a> {
	pub changes: &'a Changes,
	/// The files in the order they are read.
	pub order: &'a [usize],
	pub question: Option<&'a Question>,
	pub notes: &'a [Arc<Note>],
	pub draft: Option<&'a Note>,
	/// In two columns: as it was and as it is.
	pub split: bool,
}

impl Page<'_> {
	pub fn items(&self) -> Vec<Item> {
		let mut items = Vec::new();
		for (place, &file) in self.order.iter().enumerate() {
			// The first file has no head of its own: the bar over the page is always there.
			if place > 0 {
				if !self.split {
					items.push(Item::Space { height: 8 });
				}
				items.push(Item::Head { file });
			}
			self.file(file, &self.changes.files[file], &mut items);
		}
		// What was written about a file that is as it was before.
		let lost = |note: &Note| !self.changes.files.iter().any(|file| file.path == note.path);
		let notes = self.notes.iter().filter(|note| lost(note));
		items.extend(notes.map(|note| Item::Note {
			file: None,
			note: note.id,
			before: false,
		}));
		if self.draft.is_some_and(lost) {
			items.push(Item::Draft {
				file: None,
				before: false,
			});
		}
		if self.order.len() > 1 {
			items.push(Item::End);
		}
		items
	}

	fn file(&self, file: usize, change: &FileChange, items: &mut Vec<Item>) {
		if tells(change) {
			items.push(Item::Told { file });
		}
		let lines = self.lines(file, change);
		// What is said, by the row it goes under. Without one it goes on top.
		let mut said: Vec<(Option<usize>, Item)> = Vec::new();
		let last_with =
			|wanted: &dyn Fn(usize) -> bool| lines.iter().rposition(|item| item.rows().any(wanted));
		let about = self.question.and_then(|question| question.about.as_ref());
		if let Some(about) = about.filter(|about| about.path == change.path)
			&& let Some(at) = last_with(&|row| is_asked(&change.rows[row], about.number))
		{
			said.push((Some(at), Item::Question { file }));
		}
		let place = |note: &Note| {
			let fold = note.fold(change);
			let at = last_with(&|row| match &change.rows[row] {
				Row::Line(line) => note.is_about(line.number, line.change),
				Row::Fold { .. } => note.standing == Standing::Hidden && fold == Some(row),
			});
			(at, self.split && note.lines.iter().all(|line| line.removed))
		};
		for note in self.notes.iter().filter(|note| note.path == change.path) {
			let (at, before) = place(note);
			let item = Item::Note {
				file: Some(file),
				note: note.id,
				before,
			};
			said.push((at, item));
		}
		if let Some(draft) = self.draft.filter(|draft| draft.path == change.path) {
			let (at, before) = place(draft);
			let item = Item::Draft {
				file: Some(file),
				before,
			};
			said.push((at, item));
		}
		said.sort_by_key(|(at, _)| *at);
		let mut said = said.into_iter().peekable();
		while let Some((_, item)) = said.next_if(|(at, _)| at.is_none()) {
			items.push(item);
		}
		for (index, line) in lines.into_iter().enumerate() {
			items.push(line);
			while let Some((_, item)) = said.next_if(|(at, _)| *at == Some(index)) {
				items.push(item);
			}
		}
	}

	fn lines(&self, file: usize, change: &FileChange) -> Vec<Item> {
		if change.rows.is_empty() {
			return Vec::new();
		}
		if !self.split {
			let rows = (0..change.rows.len()).map(|row| Item::Row { file, row });
			return std::iter::once(Item::Space { height: 6 })
				.chain(rows)
				.collect();
		}
		let (above, below) = (Item::Space { height: 6 }, Item::Space { height: 10 });
		let mut lines = Vec::new();
		let mut inside = false;
		for (before, now) in change.columns() {
			let folds = now.is_some_and(|row| matches!(change.rows[row], Row::Fold { .. }));
			if folds == inside {
				lines.push(if inside { below } else { above });
				inside = !inside;
			}
			let item = match now {
				Some(row) if folds => Item::Row { file, row },
				_ => Item::Pair { file, before, now },
			};
			lines.push(item);
		}
		if inside {
			lines.push(below);
		}
		lines
	}
}

/// Whether there is something to say of a file besides its lines.
fn tells(file: &FileChange) -> bool {
	use astreo_engine::Fate;
	file.unshown.is_some() || matches!(file.fate, Fate::Removed | Fate::Renamed { .. })
}

/// Whether a question about a line of a file as it is now is about this row.
pub fn is_asked(row: &Row, number: u32) -> bool {
	matches!(row, Row::Line(line) if line.number == number && line.change != LineChange::Removed)
}

/// Tells the list which rows changed, so what the person is reading stays where it is.
pub fn replace(list: &ListState, old: &[Item], new: &[Item]) {
	if old.is_empty() {
		return list.reset(new.len());
	}
	let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
	let rest = old.len().min(new.len()) - same;
	let same_end = old
		.iter()
		.rev()
		.zip(new.iter().rev())
		.take(rest)
		.take_while(|(a, b)| a == b)
		.count();
	list.splice(same..old.len() - same_end, new.len() - same - same_end);
}

/// Where a text has some words, whatever their case.
pub fn places_of(wanted: &str, text: &str) -> Vec<Range<usize>> {
	let wanted: Vec<char> = wanted.chars().flat_map(char::to_lowercase).collect();
	let mut places: Vec<Range<usize>> = Vec::new();
	if wanted.is_empty() {
		return places;
	}
	for (start, _) in text.char_indices() {
		if places.last().is_some_and(|last| start < last.end) {
			continue;
		}
		let mut left = wanted.iter();
		for (at, c) in text[start..].char_indices() {
			if !c.to_lowercase().all(|c| left.next() == Some(&c)) {
				break;
			}
			if left.len() == 0 {
				places.push(start..start + at + c.len_utf8());
				break;
			}
		}
	}
	places
}
