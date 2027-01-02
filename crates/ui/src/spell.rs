//! Code as it is safe to read: what would reorder it or hide in it is written out, so what the
//! person approves is what runs.

use std::{fmt::Write, ops::Range};

use gpui::SharedString;

/// A tab reaches the next of these columns.
pub(crate) const TAB: usize = 4;

/// Where each byte of a text is once it is spelled, and back.
pub(crate) struct Places {
	swaps: Vec<Swap>,
	/// How long it is as it was given and as it is shown.
	len: usize,
	shown_len: usize,
}

/// Something that is shown in another way than it is.
#[derive(Clone, Copy)]
struct Swap {
	at: usize,
	len: usize,
	shown_at: usize,
	shown_len: usize,
}

/// A character that changes the order of others, breaks the line for who runs it and not for who
/// reads it, or is not seen.
pub(crate) fn is_odd(c: char) -> bool {
	matches!(
		c,
		'\u{ad}'
			| '\u{61c}' | '\u{180e}'
			| '\u{200b}' | '\u{200e}'
			| '\u{200f}' | '\u{2028}'..='\u{202e}'
			| '\u{2060}'..='\u{206f}'
			| '\u{feff}' | '\u{fff9}'..='\u{fffb}'
			| '\u{e0000}'..='\u{e0fff}'
	)
}

/// A line of code, with its tabs as room.
pub(crate) fn spell_line(text: SharedString) -> (SharedString, Places) {
	spell(text, |c| c.is_control() || is_odd(c))
}

/// Code inside other text, which takes care of its tabs and its lines.
pub(crate) fn spell_text(text: SharedString) -> (SharedString, Places) {
	spell(text, |c| {
		c.is_control() && !matches!(c, '\t' | '\n') || is_odd(c)
	})
}

fn spell(text: SharedString, is_swapped: impl Fn(char) -> bool) -> (SharedString, Places) {
	let mut places = Places {
		swaps: Vec::new(),
		len: text.len(),
		shown_len: text.len(),
	};
	if !text.chars().any(&is_swapped) {
		return (text, places);
	}
	let mut out = String::with_capacity(text.len() + 64);
	let mut column = 0;
	for (at, c) in text.char_indices() {
		if !is_swapped(c) {
			out.push(c);
			column += 1;
			continue;
		}
		let shown_at = out.len();
		column += write_out(c, column, &mut out);
		places.swaps.push(Swap {
			at,
			len: c.len_utf8(),
			shown_at,
			shown_len: out.len() - shown_at,
		});
	}
	places.shown_len = out.len();
	(out.into(), places)
}

/// Writes what is shown for a character and says how many columns it takes.
fn write_out(c: char, column: usize, out: &mut String) -> usize {
	if c == '\t' {
		let room = TAB - column % TAB;
		out.extend(std::iter::repeat_n(' ', room));
		return room;
	}
	let from = out.len();
	// Writing to a string does not fail.
	write!(out, "‹U+{:04X}›", u32::from(c)).ok();
	out[from..].chars().count()
}

/// The letters that fit before this place of a line of code, as it is shown.
pub fn code_columns(text: &str) -> usize {
	let mut out = String::new();
	text.chars().fold(0, |column, c| {
		if c.is_control() || is_odd(c) {
			out.clear();
			column + write_out(c, column, &mut out)
		} else {
			column + 1
		}
	})
}

impl Places {
	pub fn to_shown(&self, at: usize) -> usize {
		let before = self.swaps.partition_point(|swap| swap.at < at);
		match before.checked_sub(1).map(|last| self.swaps[last]) {
			Some(swap) => swap.shown_at + swap.shown_len + at.saturating_sub(swap.at + swap.len),
			None => at,
		}
		.min(self.shown_len)
	}

	/// The closest place of the text as it was given.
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

	pub fn range_to_shown(&self, range: &Range<usize>) -> Range<usize> {
		self.to_shown(range.start)..self.to_shown(range.end)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_tab_goes_up_to_the_next_column() {
		let (shown, places) = spell_line("\tlet é\t= 1;".into());
		assert_eq!(shown, "    let é   = 1;");
		// The same letters, before and after.
		assert_eq!(&shown[places.range_to_shown(&(1..4))], "let");
		assert_eq!(&shown[places.range_to_shown(&(8..9))], "=");
		assert_eq!(code_columns("\tlet é\t"), 12);
	}

	#[test]
	fn what_would_reorder_or_hide_is_written_out() {
		let line = "if\u{202e} a\u{200b}\u{2028}\tb";
		let (shown, places) = spell_line(line.into());
		assert_eq!(shown, "if‹U+202E› a‹U+200B›‹U+2028›    b");
		assert_eq!(code_columns(line), shown.chars().count());
		let b = line.len() - 1;
		assert_eq!(&shown[places.range_to_shown(&(b..b + 1))], "b");
		let (text, _) = spell_text("rm \u{202e}a\n\tb\u{7}".into());
		assert_eq!(text, "rm ‹U+202E›a\n\tb‹U+0007›");
		// What is written with tags, which nothing draws.
		assert_eq!(spell_line("ok\u{e0041}".into()).0, "ok‹U+E0041›");
	}
}
