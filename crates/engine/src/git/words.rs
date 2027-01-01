use std::{collections::HashMap, ops::Range};

use imara_diff::{Algorithm, Diff, InternedInput};

/// A block with more pairs of lines to look at than this was rewritten, not edited.
const MOST_PAIRS: usize = 16_384;
/// In a longer line the eye does not follow the pieces.
const LONGEST_LINE: usize = 2_000;
/// How much of a line has to stay, from 0 to 1, for it to be the same line with changes: of the
/// shorter one, and of the longer one.
const KEPT_OF_SHORTER: f32 = 0.5;
const KEPT_OF_LONGER: f32 = 0.3;

pub(super) type Words = Vec<Range<usize>>;

/// For some lines that were replaced by others, the pieces of each one that are the change. A line
/// that is new as a whole, or nearly, has none.
pub(super) fn changed_words(removed: &[&str], added: &[&str]) -> (Vec<Words>, Vec<Words>) {
	let mut of_removed = vec![Words::new(); removed.len()];
	let mut of_added = vec![Words::new(); added.len()];
	for (old, new) in pairs(removed, added) {
		(of_removed[old], of_added[new]) = compare(removed[old], added[new]);
	}
	(of_removed, of_added)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Space,
	Word,
	Sign,
}

fn kind(c: char) -> Kind {
	if c.is_whitespace() {
		Kind::Space
	} else if c.is_alphanumeric() || c == '_' {
		Kind::Word
	} else {
		Kind::Sign
	}
}

/// The words of a line, each of its signs, and its spaces.
fn tokens(line: &str) -> impl Iterator<Item = &str> {
	let mut rest = line;
	std::iter::from_fn(move || {
		let first = rest.chars().next()?;
		let end = match kind(first) {
			Kind::Sign => first.len_utf8(),
			same => rest.find(|c| kind(c) != same).unwrap_or(rest.len()),
		};
		let (token, after) = rest.split_at(end);
		rest = after;
		Some(token)
	})
}

fn is_space(token: &str) -> bool {
	token.starts_with(char::is_whitespace)
}

/// Which removed line became which added line, in the order both are written.
pub(crate) fn pairs(removed: &[&str], added: &[&str]) -> Vec<(usize, usize)> {
	let (rows, columns) = (removed.len(), added.len());
	if rows * columns == 0 || rows * columns > MOST_PAIRS {
		return Vec::new();
	}
	let mut known = HashMap::new();
	let old: Vec<_> = removed
		.iter()
		.map(|line| Content::new(line, &mut known))
		.collect();
	let new: Vec<_> = added
		.iter()
		.map(|line| Content::new(line, &mut known))
		.collect();
	// The best that can be made with the lines from each pair on.
	let mut best = vec![0.0_f32; (rows + 1) * (columns + 1)];
	let at = |row: usize, column: usize| row * (columns + 1) + column;
	let mut alike = vec![0.0_f32; rows * columns];
	for row in (0..rows).rev() {
		for column in (0..columns).rev() {
			let pair = old[row].likeness(&new[column]);
			alike[row * columns + column] = pair;
			let paired = if pair > 0.0 {
				pair + best[at(row + 1, column + 1)]
			} else {
				0.0
			};
			best[at(row, column)] = paired
				.max(best[at(row + 1, column)])
				.max(best[at(row, column + 1)]);
		}
	}
	let (mut row, mut column) = (0, 0);
	let mut pairs = Vec::new();
	while row < rows && column < columns {
		let pair = alike[row * columns + column];
		if pair > 0.0 && best[at(row, column)] == pair + best[at(row + 1, column + 1)] {
			pairs.push((row, column));
			(row, column) = (row + 1, column + 1);
		} else if best[at(row, column)] == best[at(row, column + 1)] {
			column += 1;
		} else {
			row += 1;
		}
	}
	pairs
}

/// What a line is made of, in any order.
struct Content {
	/// Each token, as a number, and how long it is. Sorted.
	tokens: Vec<(u32, u32)>,
	len: u32,
}

impl Content {
	fn new<'a>(line: &'a str, known: &mut HashMap<&'a str, u32>) -> Self {
		if line.len() > LONGEST_LINE {
			return Self {
				tokens: Vec::new(),
				len: 0,
			};
		}
		let mut tokens: Vec<_> = tokens(line)
			.filter(|token| !is_space(token))
			.map(|token| {
				let next = known.len() as u32;
				(*known.entry(token).or_insert(next), token.len() as u32)
			})
			.collect();
		tokens.sort_unstable();
		let len = tokens.iter().map(|(_, len)| len).sum();
		Self { tokens, len }
	}

	/// Zero for lines that have nothing to do with each other.
	fn likeness(&self, other: &Self) -> f32 {
		let (mut a, mut b) = (
			self.tokens.iter().peekable(),
			other.tokens.iter().peekable(),
		);
		let mut same = 0;
		while let (Some(left), Some(right)) = (a.peek(), b.peek()) {
			match left.0.cmp(&right.0) {
				std::cmp::Ordering::Less => _ = a.next(),
				std::cmp::Ordering::Greater => _ = b.next(),
				std::cmp::Ordering::Equal => {
					same += left.1;
					a.next();
					b.next();
				}
			}
		}
		kept(same, self.len, other.len).map_or(0.0, |(shorter, longer)| {
			// Above zero, so that two bad pairs are not better than a good one.
			(shorter + longer) / 2.0 - (KEPT_OF_SHORTER + KEPT_OF_LONGER) / 2.0 + 0.01
		})
	}
}

/// How much stays of the shorter and of the longer of two lines, when it is enough.
fn kept(same: u32, one: u32, other: u32) -> Option<(f32, f32)> {
	let (shorter, longer) = (one.min(other), one.max(other));
	if shorter == 0 {
		return None;
	}
	let (shorter, longer) = (same as f32 / shorter as f32, same as f32 / longer as f32);
	(shorter >= KEPT_OF_SHORTER && longer >= KEPT_OF_LONGER).then_some((shorter, longer))
}

fn compare(old: &str, new: &str) -> (Words, Words) {
	let mut input = InternedInput::default();
	input.update_before(tokens(old));
	input.update_after(tokens(new));
	let mut diff = Diff::compute(Algorithm::MyersMinimal, &input);
	diff.postprocess_no_heuristic(&input);

	let len = |line: &str| {
		tokens(line)
			.filter(|token| !is_space(token))
			.map(str::len)
			.sum()
	};
	let (old_len, new_len): (usize, usize) = (len(old), len(new));
	let same: usize = tokens(old)
		.enumerate()
		.filter(|(at, token)| !diff.is_removed(*at as u32) && !is_space(token))
		.map(|(_, token)| token.len())
		.sum();
	if kept(same as u32, old_len as u32, new_len as u32).is_none() {
		return Default::default();
	}
	(
		marked(old, |at| diff.is_removed(at)),
		marked(new, |at| diff.is_added(at)),
	)
}

/// The changed tokens of a line as pieces a person reads: those with only a space or a sign between
/// them are one.
fn marked(line: &str, changed: impl Fn(u32) -> bool) -> Words {
	let mut words = Words::new();
	let mut start = 0;
	for (at, token) in tokens(line).enumerate() {
		let end = start + token.len();
		if changed(at as u32) {
			match words.last_mut() {
				Some(last) if is_small(&line[last.end..start]) => last.end = end,
				_ => words.push(start..end),
			}
		}
		start = end;
	}
	words.retain_mut(|word| {
		let text = &line[word.clone()];
		let edge = |c: char| c.is_whitespace() || c == ',';
		let trimmed = text.trim_start_matches(edge);
		word.start += text.len() - trimmed.len();
		word.end = word.start + trimmed.trim_end_matches(edge).len();
		word.start < word.end
	});
	// A line where only spaces or commas changed shows them as they are.
	if words.is_empty() {
		let mut start = 0;
		for (at, token) in tokens(line).enumerate() {
			let end = start + token.len();
			if changed(at as u32) {
				words.push(start..end);
			}
			start = end;
		}
	}
	words
}

fn is_small(gap: &str) -> bool {
	let mut signs = gap.chars().filter(|c| !c.is_whitespace());
	signs.next().is_none_or(|sign| kind(sign) == Kind::Sign) && signs.next().is_none()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn words<'a>(removed: &[&'a str], added: &[&'a str]) -> (Vec<Vec<&'a str>>, Vec<Vec<&'a str>>) {
		let (old, new) = changed_words(removed, added);
		let read = |lines: &[&'a str], words: Vec<Words>| {
			lines
				.iter()
				.zip(words)
				.map(|(line, words)| words.into_iter().map(|word| &line[word]).collect())
				.collect()
		};
		(read(removed, old), read(added, new))
	}

	#[test]
	fn only_what_changed_is_marked() {
		let check = |old, new, removed: &[&str], added: &[&str]| {
			let (a, b) = words(&[old], &[new]);
			assert_eq!((&a[0][..], &b[0][..]), (removed, added), "{new}");
		};
		check(
			"import { Pasos } from \"./Pasos\";",
			"import { Pasos, pasosPorHoja } from \"./Pasos\";",
			&[],
			&["pasosPorHoja"],
		);
		check(
			"<article className=\"receta\">",
			"<article className=\"receta\" data-hojas={hojas.length}>",
			&[],
			&["data-hojas={hojas.length}"],
		);
		check(
			"type Props = { lista: string[] };",
			"type Props = { lista: string[]; desde?: number };",
			&[],
			&["; desde?: number"],
		);
		check(
			"  return a.b(c, d);",
			"  return x.y(c, d);",
			&["a.b"],
			&["x.y"],
		);
		check("año = 1 + uno", "año = 1 + única", &["uno"], &["única"]);
		check("\tgo();", "\t\tgo();", &["\t"], &["\t\t"]);
	}

	#[test]
	fn a_new_line_has_no_marks() {
		let (old, new) = words(
			&["const a = 1;"],
			&["const hojas = pasosPorHoja(pasos, 20);"],
		);
		assert_eq!((old, new), (vec![vec![]], vec![vec![]]));
	}

	#[test]
	fn a_line_is_compared_with_the_one_it_was() {
		let (old, new) = words(
			&["<Pasos lista={pasos} />"],
			&[
				"{hojas.map((hoja, i) => (",
				"  <Pasos key={i} lista={hoja} />",
				"))}",
			],
		);
		assert_eq!(old, [["pasos"]]);
		assert_eq!(new, [vec![], vec!["key={i}", "hoja"], vec![]]);
	}
}
