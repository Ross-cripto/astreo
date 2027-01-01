//! What is selected, and what of it is copied.

use std::{ops::Range, sync::Arc};

use super::parse::Row;

/// A place in the text: a row and a byte of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
	pub row: usize,
	pub at: usize,
}

/// From where the pointer went down to where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selection {
	pub anchor: Place,
	pub head: Place,
}

impl Selection {
	pub fn ends(&self) -> (Place, Place) {
		(self.anchor.min(self.head), self.anchor.max(self.head))
	}

	pub fn is_empty(&self) -> bool {
		self.anchor == self.head
	}

	/// The bytes of a row that are selected. Text that shrank since is left out.
	pub fn in_row(&self, row: usize, text: &str) -> Option<Range<usize>> {
		let (start, end) = self.ends();
		if self.is_empty() || row < start.row || row > end.row {
			return None;
		}
		let from = if row == start.row { start.at } else { 0 };
		let to = if row == end.row { end.at } else { text.len() };
		Some(floor(text, from)..floor(text, to))
	}
}

fn floor(text: &str, at: usize) -> usize {
	let mut at = at.min(text.len());
	while !text.is_char_boundary(at) {
		at -= 1;
	}
	at
}

/// The selected text: lists with their marks, code as it is, tables with tabs between cells.
pub(crate) fn copy(rows: &[Arc<Row>], selection: Selection) -> String {
	let (start, end) = selection.ends();
	let mut out = String::new();
	for (index, row) in rows.iter().enumerate().take(end.row + 1).skip(start.row) {
		let Some(range) = selection.in_row(index, &row.text) else {
			continue;
		};
		// Where the selection begins in the middle of a row, it has no mark to bring.
		let whole = range.start == 0;
		if index > start.row {
			out.push_str(row.join.text());
		}
		if whole {
			out.push_str(&row.prefix());
		}
		out.push_str(&row.text[range]);
	}
	out
}

/// The word around a byte: letters, digits and `_` together, or the one sign that is there.
pub(crate) fn word(text: &str, at: usize) -> Range<usize> {
	let at = floor(text, at);
	let word = |c: char| c.is_alphanumeric() || c == '_';
	let start = text[..at]
		.char_indices()
		.rev()
		.take_while(|(_, c)| word(*c))
		.last()
		.map_or(at, |(start, _)| start);
	let end = at
		+ text[at..]
			.find(|c: char| !word(c))
			.unwrap_or(text.len() - at);
	if start == end {
		return at..at + text[at..].chars().next().map_or(0, char::len_utf8);
	}
	start..end
}

/// What a triple click takes: a line of code, or the whole row.
pub(crate) fn line(text: &str, at: usize) -> Range<usize> {
	let at = floor(text, at);
	let start = text[..at].rfind('\n').map_or(0, |line| line + 1);
	let end = text[at..].find('\n').map_or(text.len(), |line| at + line);
	start..end
}
