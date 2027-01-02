//! The links on the visible screen: the ones programs mark (OSC 8) and plain addresses.

use std::sync::Arc;

use alacritty_terminal::{Term, grid::Dimensions, index::Line, term::cell::Flags};

use super::{Link, LinkSpan, screen::row_cells};

const SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];
pub(super) const LONGEST: usize = 2048;
/// How far past the screen a wrapped line is followed, so an address is never cut by its edge.
const BEYOND: i32 = 32;

struct Glyph {
	c: char,
	/// Row and column on the screen; outside it for what only completes an address.
	row: i32,
	column: u16,
	cells: u16,
	marked: Option<Arc<str>>,
}

pub(super) fn find<T>(term: &Term<T>) -> Vec<Link> {
	let offset = term.grid().display_offset() as i32;
	let rows = term.screen_lines() as i32;
	let (top, bottom) = (term.topmost_line().0, term.bottommost_line().0);
	let wraps = |line: i32| row_cells(term, Line(line)).1;

	let mut first = -offset;
	while first > top && first > -offset - BEYOND && wraps(first - 1) {
		first -= 1;
	}
	let last = rows - 1 - offset;

	let mut links = Vec::new();
	let mut glyphs = Vec::new();
	let mut line = first;
	while line <= bottom && (line <= last || (!glyphs.is_empty() && line <= last + BEYOND)) {
		let (cells, goes_on) = row_cells(term, Line(line));
		for (column, cell) in cells {
			if cell
				.flags
				.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
			{
				continue;
			}
			glyphs.push(Glyph {
				c: cell.c,
				row: line + offset,
				column: column.0 as u16,
				cells: if cell.flags.contains(Flags::WIDE_CHAR) {
					2
				} else {
					1
				},
				marked: cell.hyperlink().map(|link| link.uri().into()),
			});
		}
		if !goes_on || line == bottom || line == last + BEYOND {
			in_line(&glyphs, rows, &mut links);
			glyphs.clear();
		}
		line += 1;
	}
	links
}

fn in_line(glyphs: &[Glyph], rows: i32, links: &mut Vec<Link>) {
	let mut at = 0;
	while at < glyphs.len() {
		if let Some(url) = &glyphs[at].marked {
			let length = glyphs[at..]
				.iter()
				.take_while(|glyph| glyph.marked.as_ref() == Some(url))
				.count();
			if allowed(url) {
				push(url.clone(), &glyphs[at..at + length], rows, links);
			}
			at += length;
		} else if let Some(length) = address(&glyphs[at..]) {
			let url: String = glyphs[at..at + length]
				.iter()
				.map(|glyph| glyph.c)
				.collect();
			if allowed(&url) {
				push(url.into(), &glyphs[at..at + length], rows, links);
			}
			at += length;
		} else {
			at += 1;
		}
	}
}

/// How many glyphs from the start are an address written in the text.
fn address(glyphs: &[Glyph]) -> Option<usize> {
	let starts = |scheme: &str| {
		glyphs.len() > scheme.len()
			&& scheme
				.chars()
				.zip(glyphs)
				.all(|(c, glyph)| glyph.c.eq_ignore_ascii_case(&c))
	};
	let scheme = SCHEMES.into_iter().find(|scheme| starts(scheme))?;
	let mut length = glyphs
		.iter()
		// What is longer is not a link, and its end is looked at many times.
		.take(LONGEST + 1)
		.take_while(|glyph| {
			glyph.marked.is_none()
				&& !glyph.c.is_whitespace()
				&& !glyph.c.is_control()
				&& !"<>\"'`{}|\\^".contains(glyph.c)
		})
		.count();
	// Punctuation that ends a sentence, and brackets that the address did not open.
	let unopened = |open: char, close: char| {
		glyphs[..length].iter().fold(0_isize, |over, glyph| {
			over + isize::from(glyph.c == close) - isize::from(glyph.c == open)
		})
	};
	// How many more close than open, counted once: a line can be long.
	let mut round = unopened('(', ')');
	let mut square = unopened('[', ']');
	while length > scheme.len() {
		match glyphs[length - 1].c {
			')' if round > 0 => round -= 1,
			']' if square > 0 => square -= 1,
			'.' | ',' | ';' | ':' | '!' | '?' => {}
			_ => break,
		}
		length -= 1;
	}
	(length > scheme.len()).then_some(length)
}

fn allowed(url: &str) -> bool {
	url.len() <= LONGEST
		&& !url.chars().any(|c| c.is_control() || c.is_whitespace())
		&& SCHEMES.iter().any(|scheme| {
			url.get(..scheme.len())
				.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
		})
}

fn push(url: Arc<str>, glyphs: &[Glyph], rows: i32, links: &mut Vec<Link>) {
	let mut spans: Vec<LinkSpan> = Vec::new();
	for glyph in glyphs.iter().filter(|glyph| (0..rows).contains(&glyph.row)) {
		let (row, end) = (glyph.row as u16, glyph.column + glyph.cells);
		match spans.last_mut() {
			Some(span) if span.row == row => span.end = end,
			_ => spans.push(LinkSpan {
				row,
				start: glyph.column,
				end,
			}),
		}
	}
	if !spans.is_empty() {
		links.push(Link { url, spans });
	}
}
