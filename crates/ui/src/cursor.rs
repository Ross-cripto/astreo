//! The row the keyboard is on, in a list that the arrows walk.

/// Every step takes the rows that can be chosen, in order: `0..count`, or what a filter leaves of
/// it. In a list without any it is on none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
	at: Option<usize>,
	goes_around: bool,
}

impl Cursor {
	/// One for which the first row comes after the last.
	pub fn around() -> Self {
		Self {
			at: None,
			goes_around: true,
		}
	}

	pub fn at(&self) -> Option<usize> {
		self.at
	}

	pub fn go(&mut self, row: impl Into<Option<usize>>) {
		self.at = row.into();
	}

	pub fn next(&mut self, mut rows: impl DoubleEndedIterator<Item = usize> + Clone) {
		let after = rows.clone().find(|row| self.at.is_none_or(|at| *row > at));
		self.at = after.or_else(|| match self.goes_around {
			true => rows.next(),
			false => rows.next_back(),
		});
	}

	pub fn previous(&mut self, mut rows: impl DoubleEndedIterator<Item = usize> + Clone) {
		let before = rows.clone().rfind(|row| self.at.is_none_or(|at| *row < at));
		self.at = before.or_else(|| match self.goes_around {
			true => rows.next_back(),
			false => rows.next(),
		});
	}

	pub fn first(&mut self, mut rows: impl Iterator<Item = usize>) {
		self.at = rows.next();
	}

	pub fn last(&mut self, mut rows: impl DoubleEndedIterator<Item = usize>) {
		self.at = rows.next_back();
	}

	/// The list is another: where its row is gone, it goes to the closest one before it.
	pub fn keep_in(&mut self, mut rows: impl DoubleEndedIterator<Item = usize> + Clone) {
		if let Some(at) = self.at {
			let closest = rows.clone().rfind(|row| *row <= at);
			self.at = closest.or_else(|| rows.next());
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn it_walks_over_what_can_be_chosen() {
		let rows = [1, 2, 4].into_iter();
		let mut cursor = Cursor::default();
		let mut walk = |step: fn(&mut Cursor, std::array::IntoIter<usize, 3>)| {
			step(&mut cursor, rows.clone());
			cursor.at()
		};
		let (next, previous) = (
			Cursor::next as fn(&mut _, _),
			Cursor::previous as fn(&mut _, _),
		);
		assert_eq!([next; 4].map(&mut walk), [1, 2, 4, 4].map(Some));
		assert_eq!([previous; 3].map(&mut walk), [2, 1, 1].map(Some));
		assert_eq!([Cursor::last, Cursor::first].map(walk), [4, 1].map(Some));
		let mut around = Cursor::around();
		around.previous(rows.clone());
		assert_eq!(around.at(), Some(4));
		around.next(rows.clone());
		assert_eq!(around.at(), Some(1));
		around.previous(rows);
		assert_eq!(around.at(), Some(4));
	}

	#[test]
	fn a_list_that_shrinks_keeps_it_inside() {
		let mut cursor = Cursor::default();
		cursor.keep_in(0..3);
		assert_eq!(cursor.at(), None);
		cursor.go(7);
		cursor.keep_in((0..5).filter(|row| *row != 4));
		assert_eq!(cursor.at(), Some(3));
		cursor.keep_in(4..6);
		assert_eq!(cursor.at(), Some(4));
		for step in [Cursor::next, Cursor::previous, Cursor::keep_in] {
			cursor.go(2);
			step(&mut cursor, 0..0);
			assert_eq!(cursor.at(), None);
		}
	}
}
