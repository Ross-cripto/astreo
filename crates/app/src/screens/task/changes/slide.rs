//! How far to the side the code is, for the lines that are longer than their column.

use std::ops::Range;

use astreo_ui::code_columns;
use gpui::{Pixels, px};

#[derive(Default)]
pub struct Slide {
	by: Pixels,
	/// How wide a letter is.
	letter: Pixels,
	/// What there is for the code of a line.
	room: Pixels,
	/// The letters of the longest line.
	longest: usize,
}

impl Slide {
	pub fn by(&self) -> Pixels {
		self.by
	}

	pub fn set_lines<'a>(&mut self, lines: impl Iterator<Item = &'a str>) {
		self.longest = lines.map(code_columns).max().unwrap_or(0);
	}

	pub fn fit(&mut self, letter: Pixels, room: Pixels) {
		(self.letter, self.room) = (letter, room);
		self.to(self.by);
	}

	pub fn to(&mut self, by: Pixels) {
		let most = self.letter * self.longest as f32 - self.room;
		self.by = by.min(most).max(px(0.));
	}

	/// Shows these letters of a line.
	pub fn reveal(&mut self, line: &str, letters: &Range<usize>) {
		let x = |letter: usize| self.letter * code_columns(&line[..letter]) as f32;
		let (start, end) = (x(letters.start), x(letters.end));
		if start < self.by || end > self.by + self.room {
			self.to(end - self.room);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn slide() -> Slide {
		let mut slide = Slide::default();
		slide.set_lines(["short", "\tthe longest of them"].into_iter());
		slide.fit(px(10.), px(100.));
		slide
	}

	#[test]
	fn it_stops_at_the_end_of_the_longest_line() {
		let mut slide = slide();
		slide.to(px(1000.));
		assert_eq!(slide.by(), px(130.));
		slide.to(px(-20.));
		assert_eq!(slide.by(), px(0.));
	}

	#[test]
	fn what_is_found_comes_into_sight() {
		let mut slide = slide();
		slide.reveal("\tthe longest of them", &(5..12));
		assert_eq!(slide.by(), px(50.));
		slide.reveal("short", &(0..5));
		assert_eq!(slide.by(), px(0.));
	}
}
