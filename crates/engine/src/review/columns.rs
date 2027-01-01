//! A file in two columns: as it was and as it is.

use crate::{FileChange, LineChange, Row, git::alike};

/// The rows of a file that go side by side, by their place in it. What did not change is in both.
pub type Columns = Vec<(Option<usize>, Option<usize>)>;

impl FileChange {
	/// Its rows in two columns. A line that was changed goes beside what it is now.
	pub fn columns(&self) -> Columns {
		let mut columns = Columns::new();
		let (mut removed, mut added) = (Vec::new(), Vec::new());
		for (at, row) in self.rows.iter().enumerate() {
			match row {
				Row::Line(line) if line.change == LineChange::Removed => {
					removed.push((at, &*line.code.text));
				}
				Row::Line(line) if line.change == LineChange::Added => {
					added.push((at, &*line.code.text));
				}
				_ => {
					block(&mut removed, &mut added, &mut columns);
					columns.push((Some(at), Some(at)));
				}
			}
		}
		block(&mut removed, &mut added, &mut columns);
		columns
	}
}

/// Takes some lines that others replaced.
fn block(removed: &mut Vec<(usize, &str)>, added: &mut Vec<(usize, &str)>, columns: &mut Columns) {
	let alike = alike(&code(removed), &code(added));
	let (mut old, mut new) = (0, 0);
	// What is between two pairs has nothing in common, so it goes from the top.
	for (old_end, new_end) in alike.into_iter().chain([(removed.len(), added.len())]) {
		while old < old_end || new < new_end {
			let side =
				|lines: &[(usize, &str)], at: usize, end: usize| (at < end).then(|| lines[at].0);
			columns.push((side(removed, old, old_end), side(added, new, new_end)));
			(old, new) = ((old + 1).min(old_end), (new + 1).min(new_end));
		}
		if let (Some((before, _)), Some((now, _))) = (removed.get(old_end), added.get(new_end)) {
			columns.push((Some(*before), Some(*now)));
			(old, new) = (old_end + 1, new_end + 1);
		}
	}
	removed.clear();
	added.clear();
}

fn code<'a>(lines: &[(usize, &'a str)]) -> Vec<&'a str> {
	lines.iter().map(|(_, code)| *code).collect()
}
