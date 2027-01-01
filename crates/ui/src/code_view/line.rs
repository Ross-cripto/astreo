//! A line as it is painted: with its tabs as room, what would reorder it or hide written out, and
//! cut in pieces when it is too long to be shaped as one.

use std::{fmt::Write, ops::Range};

use gpui::SharedString;

use super::CodeRow;
use crate::{BarKind, LineChange, Token};

/// A tab reaches the next of these columns.
const TAB: usize = 4;
/// Shaping takes time for each letter, and of a longer line most of them are out of sight.
const PIECE: usize = 1024;

pub(super) struct Shown {
	pub number: Option<u32>,
	pub change: LineChange,
	pub bar: Option<BarKind>,
	/// In bytes of what is shown.
	pub words: Vec<Range<usize>>,
	pub pieces: Vec<Piece>,
	/// How much room is before its first letter, in columns, and how much one step of it takes.
	pub indent: usize,
	pub step: usize,
	swaps: Vec<Swap>,
	/// How long it is as it was given and as it is shown.
	len: usize,
	shown_len: usize,
}

pub(super) struct Piece {
	/// Where it starts in what is shown.
	pub start: usize,
	pub text: SharedString,
	pub tokens: Vec<(Range<usize>, Token)>,
	/// Every letter is as wide as any other.
	pub plain: bool,
}

/// Something that is shown in another way than it is.
#[derive(Clone, Copy)]
struct Swap {
	at: usize,
	len: usize,
	shown_at: usize,
	shown_len: usize,
}

fn is_odd(c: char) -> bool {
	c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

impl Shown {
	pub fn new(row: CodeRow) -> Self {
		let mut shown = Self {
			number: row.number,
			change: row.change,
			bar: row.bar,
			words: Vec::new(),
			pieces: Vec::new(),
			indent: 0,
			step: if row.text.starts_with('\t') { TAB } else { 2 },
			swaps: Vec::new(),
			len: row.text.len(),
			shown_len: 0,
		};
		let text = if row.text.chars().any(is_odd) {
			shown.swap(&row.text).into()
		} else {
			row.text
		};
		shown.shown_len = text.len();
		shown.indent = text.len() - text.trim_start_matches(' ').len();
		let words = row.words.iter();
		shown.words = words.map(|word| shown.range_to_shown(word)).collect();
		let tokens = row.tokens.into_iter();
		let tokens = tokens.map(|(range, token)| (shown.range_to_shown(&range), token));
		shown.pieces = cut(text, tokens.collect());
		shown
	}

	fn swap(&mut self, text: &str) -> String {
		let mut out = String::with_capacity(text.len() + 64);
		let mut column = 0;
		for (at, c) in text.char_indices() {
			if !is_odd(c) {
				out.push(c);
				column += 1;
				continue;
			}
			let shown_at = out.len();
			if c == '\t' {
				let room = TAB - column % TAB;
				out.extend(std::iter::repeat_n(' ', room));
				column += room;
			} else {
				// Writing to a string does not fail.
				write!(out, "‹U+{:04X}›", u32::from(c)).ok();
				column += out[shown_at..].chars().count();
			}
			self.swaps.push(Swap {
				at,
				len: c.len_utf8(),
				shown_at,
				shown_len: out.len() - shown_at,
			});
		}
		out
	}

	pub fn to_shown(&self, at: usize) -> usize {
		let before = self.swaps.partition_point(|swap| swap.at < at);
		match before.checked_sub(1).map(|last| self.swaps[last]) {
			Some(swap) => swap.shown_at + swap.shown_len + at.saturating_sub(swap.at + swap.len),
			None => at,
		}
		.min(self.shown_len)
	}

	/// The closest place of the line as it was given.
	pub fn to_given(&self, shown: usize) -> usize {
		let before = self.swaps.partition_point(|swap| swap.shown_at < shown);
		match before.checked_sub(1).map(|last| self.swaps[last]) {
			Some(swap) => {
				let inside = shown - swap.shown_at;
				if inside >= swap.shown_len {
					swap.at + swap.len + inside - swap.shown_len
				} else if inside * 2 < swap.shown_len {
					swap.at
				} else {
					swap.at + swap.len
				}
			}
			None => shown,
		}
		.min(self.len)
	}

	fn range_to_shown(&self, range: &Range<usize>) -> Range<usize> {
		self.to_shown(range.start)..self.to_shown(range.end)
	}
}

/// The tokens come in order, in bytes of `text`.
fn cut(text: SharedString, tokens: Vec<(Range<usize>, Token)>) -> Vec<Piece> {
	if text.len() <= PIECE {
		return vec![Piece {
			start: 0,
			plain: text.is_ascii(),
			text,
			tokens,
		}];
	}
	let mut pieces = Vec::with_capacity(text.len() / PIECE + 1);
	let (mut start, mut first) = (0, 0);
	while start < text.len() {
		let mut end = (start + PIECE).min(text.len());
		while !text.is_char_boundary(end) {
			end -= 1;
		}
		let mut own = Vec::new();
		while let Some((range, token)) = tokens.get(first).filter(|(range, _)| range.start < end) {
			own.push((
				range.start.max(start) - start..range.end.min(end) - start,
				*token,
			));
			// What is left of it goes in the next piece.
			if range.end > end {
				break;
			}
			first += 1;
		}
		let part = &text[start..end];
		pieces.push(Piece {
			start,
			plain: part.is_ascii(),
			text: part.to_owned().into(),
			tokens: own,
		});
		start = end;
	}
	pieces
}

#[cfg(test)]
mod tests {
	use super::*;

	fn shown(text: &str, tokens: Vec<(Range<usize>, Token)>) -> Shown {
		Shown::new(CodeRow {
			text: text.to_owned().into(),
			tokens,
			..CodeRow::default()
		})
	}

	fn text(shown: &Shown) -> String {
		shown.pieces.iter().map(|piece| &*piece.text).collect()
	}

	#[test]
	fn tabs_take_room_and_are_still_one_letter() {
		let line = shown("\tif a\tb", vec![(1..3, Token::Keyword)]);
		assert_eq!(text(&line), "    if a    b");
		assert_eq!(line.pieces[0].tokens, [(4..6, Token::Keyword)]);
		assert_eq!((line.indent, line.step), (4, 4));
		for (given, shown) in [(0, 0), (1, 4), (5, 8), (6, 12), (7, 13)] {
			assert_eq!(line.to_shown(given), shown);
			assert_eq!(line.to_given(shown), given);
		}
		assert_eq!((line.to_given(1), line.to_given(3)), (0, 1));
	}

	#[test]
	fn what_would_reorder_or_hide_is_written_out() {
		let line = shown("a\u{202e}b\u{7}", Vec::new());
		assert_eq!(text(&line), "a‹U+202E›b‹U+0007›");
		assert_eq!(line.to_given(line.shown_len), 6);
	}

	#[test]
	fn a_long_line_is_cut_with_its_tokens() {
		let long = "é".repeat(PIECE);
		let all = long.len();
		let line = shown(&long, vec![(1000..all, Token::String)]);
		assert_eq!(text(&line), long);
		let tokens: usize = line
			.pieces
			.iter()
			.flat_map(|piece| &piece.tokens)
			.map(|(range, _)| range.len())
			.sum();
		assert_eq!(tokens, all - 1000);
		assert!(line.pieces.iter().all(|piece| piece.text.len() <= PIECE));
	}
}
