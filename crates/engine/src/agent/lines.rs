/// How many lines an edit added and removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Lines {
	pub added: usize,
	pub removed: usize,
}

impl Lines {
	pub fn between(old: &str, new: &str) -> Self {
		let old: Vec<&str> = old.lines().collect();
		let new: Vec<&str> = new.lines().collect();
		let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
		let end = old[start..]
			.iter()
			.rev()
			.zip(new[start..].iter().rev())
			.take_while(|(a, b)| a == b)
			.count();
		let old = &old[start..old.len() - end];
		let new = &new[start..new.len() - end];
		match distance(old, new) {
			// The distance is added + removed, and the lengths differ by added - removed.
			Some(distance) => {
				let removed = (distance + old.len() - new.len()) / 2;
				Self {
					added: distance - removed,
					removed,
				}
			}
			None => Self {
				added: new.len(),
				removed: old.len(),
			},
		}
	}

	/// Where in `new` the lines are that `old` did not have, from the first to the last of them.
	pub fn new_part(old: &str, new: &str) -> std::ops::Range<usize> {
		let old: Vec<&str> = old.lines().collect();
		let new: Vec<&str> = new.lines().collect();
		let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
		let end = old[start..]
			.iter()
			.rev()
			.zip(new[start..].iter().rev())
			.take_while(|(a, b)| a == b)
			.count();
		start..new.len() - end
	}

	pub fn and(self, other: Self) -> Self {
		Self {
			added: self.added + other.added,
			removed: self.removed + other.removed,
		}
	}
}

/// Past this many changed lines a file counts as written again, so that a huge one costs nothing.
const FAR: usize = 4000;

/// The fewest lines to take away and put to go from one to the other (Myers' greedy search).
fn distance(old: &[&str], new: &[&str]) -> Option<usize> {
	let most = (old.len() + new.len()).min(FAR);
	let middle = most as isize + 1;
	let mut furthest = vec![0usize; 2 * most + 3];
	for steps in 0..=most as isize {
		for diagonal in (-steps..=steps).step_by(2) {
			let at = (middle + diagonal) as usize;
			let down =
				diagonal == -steps || (diagonal != steps && furthest[at - 1] < furthest[at + 1]);
			let mut x = if down {
				furthest[at + 1]
			} else {
				furthest[at - 1] + 1
			};
			let mut y = (x as isize - diagonal) as usize;
			while x < old.len() && y < new.len() && old[x] == new[y] {
				x += 1;
				y += 1;
			}
			furthest[at] = x;
			if x >= old.len() && y >= new.len() {
				return Some(steps as usize);
			}
		}
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	fn lines(old: &str, new: &str) -> (usize, usize) {
		let lines = Lines::between(old, new);
		(lines.added, lines.removed)
	}

	#[test]
	fn counts_what_changed_and_nothing_else() {
		assert_eq!(lines("", ""), (0, 0));
		assert_eq!(lines("a\nb\n", "a\nb\n"), (0, 0));
		assert_eq!(lines("", "a\nb\n"), (2, 0));
		assert_eq!(lines("a\nb\n", ""), (0, 2));
		assert_eq!(lines("a\nb\nc", "a\nx\nc"), (1, 1));
		assert_eq!(lines("a\nb\nc\nd", "b\nc\nd\ne\nf"), (2, 1));
		assert_eq!(lines("one\ntwo\nthree\nfour", "two\nfour"), (0, 2));
		assert_eq!(lines("a\nsame\nb\nsame\nc", "x\nsame\ny\nsame\nz"), (3, 3));
	}

	#[test]
	fn a_file_written_again_from_end_to_end_is_all_new() {
		let old: String = (0..5000).map(|line| format!("old {line}\n")).collect();
		let new: String = (0..6000).map(|line| format!("new {line}\n")).collect();
		assert_eq!(lines(&old, &new), (6000, 5000));
	}
}
