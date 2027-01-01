//! What changes between two texts, line by line.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
	Both,
	Before,
	After,
}

/// Past this many pairs of lines the two are shown one after the other, not to keep the window.
const MOST_PAIRS: usize = 1_000_000;

pub fn compare<'a>(before: &'a str, after: &'a str) -> Vec<(Side, &'a str)> {
	let a: Vec<&str> = before.lines().collect();
	let b: Vec<&str> = after.lines().collect();
	if a.len().saturating_mul(b.len()) > MOST_PAIRS {
		let a = a.into_iter().map(|line| (Side::Before, line));
		return a
			.chain(b.into_iter().map(|line| (Side::After, line)))
			.collect();
	}
	// The longest run of lines both keep, counted from the end.
	let mut kept = vec![vec![0u32; b.len() + 1]; a.len() + 1];
	for i in (0..a.len()).rev() {
		for j in (0..b.len()).rev() {
			kept[i][j] = if a[i] == b[j] {
				kept[i + 1][j + 1] + 1
			} else {
				kept[i + 1][j].max(kept[i][j + 1])
			};
		}
	}
	let (mut i, mut j) = (0, 0);
	let mut out = Vec::new();
	while i < a.len() || j < b.len() {
		if i < a.len() && j < b.len() && a[i] == b[j] {
			out.push((Side::Both, a[i]));
			i += 1;
			j += 1;
		} else if j == b.len() || (i < a.len() && kept[i + 1][j] >= kept[i][j + 1]) {
			out.push((Side::Before, a[i]));
			i += 1;
		} else {
			out.push((Side::After, b[j]));
			j += 1;
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_changed_line_is_told_from_the_ones_both_keep() {
		assert_eq!(
			compare("a\nb\nc", "a\nx\nc\nd"),
			[
				(Side::Both, "a"),
				(Side::Before, "b"),
				(Side::After, "x"),
				(Side::Both, "c"),
				(Side::After, "d"),
			]
		);
	}
}
