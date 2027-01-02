//! A line as it is painted: spelled, and cut in pieces when it is too long to be shaped as one.

use std::ops::Range;

use gpui::SharedString;

use super::CodeRow;
use crate::{
	BarKind, LineChange, Token,
	spell::{Places, TAB, spell_line},
};

/// Shaping takes time for each letter, and of a longer line most of them are out of sight.
const PIECE: usize = 1024;

pub(crate) struct Shown {
	/// As it was given.
	pub text: SharedString,
	pub number: Option<u32>,
	pub change: LineChange,
	pub bar: Option<BarKind>,
	/// In bytes of what is shown.
	pub words: Vec<Range<usize>>,
	pub pieces: Vec<Piece>,
	/// How much room is before its first letter, in columns, and how much one step of it takes.
	pub indent: usize,
	pub step: usize,
	pub places: Places,
}

pub(crate) struct Piece {
	/// Where it starts in what is shown.
	pub start: usize,
	pub text: SharedString,
	pub tokens: Vec<(Range<usize>, Token)>,
	/// Every letter is as wide as any other.
	pub plain: bool,
}

impl Shown {
	pub fn new(row: CodeRow) -> Self {
		let step = if row.text.starts_with('\t') { TAB } else { 2 };
		let (text, places) = spell_line(row.text.clone());
		let words = row.words.iter();
		let tokens = row.tokens.into_iter();
		let tokens = tokens.map(|(range, token)| (places.range_to_shown(&range), token));
		Self {
			text: row.text,
			number: row.number,
			change: row.change,
			bar: row.bar,
			words: words.map(|word| places.range_to_shown(word)).collect(),
			indent: text.len() - text.trim_start_matches(' ').len(),
			step,
			pieces: cut(text, tokens.collect()),
			places,
		}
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
			assert_eq!(line.places.to_shown(given), shown);
			assert_eq!(line.places.to_given(shown), given);
		}
		assert_eq!((line.places.to_given(1), line.places.to_given(3)), (0, 1));
	}

	#[test]
	fn what_would_reorder_or_hide_is_written_out() {
		let line = shown("a\u{202e}b\u{7}", Vec::new());
		assert_eq!(text(&line), "a‹U+202E›b‹U+0007›");
		assert_eq!(line.places.to_given(text(&line).len()), 6);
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
