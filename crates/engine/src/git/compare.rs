use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput};

use super::words::{Words, changed_words};
use crate::{
	CodeText, LineChange, Row, RowLine,
	syntax::{Piece, Pieces, Syntax, line_without_end},
};

/// How many lines around a change are shown.
const CONTEXT: usize = 3;
/// Shown lines with fewer than this between them are coloured together.
const NEAR: usize = 40;

/// The text of a file and where its lines are.
#[derive(Default)]
pub(super) struct Text {
	pub(super) text: String,
	/// Where each line starts, and the end of the last one.
	starts: Vec<usize>,
}

impl Text {
	pub(super) fn new(text: String) -> Self {
		let mut starts = vec![0];
		starts.extend(text.split_inclusive('\n').scan(0, |at, line| {
			*at += line.len();
			Some(*at)
		}));
		Self { text, starts }
	}

	pub(super) fn lines(&self) -> usize {
		self.starts.len().saturating_sub(1)
	}

	/// The bytes of a line, without what ends it.
	fn range(&self, line: usize) -> Range<usize> {
		let (start, end) = (self.starts[line], self.starts[line + 1]);
		start..start + line_without_end(&self.text[start..end]).len()
	}

	fn line(&self, line: usize) -> &str {
		&self.text[self.range(line)]
	}
}

/// A file as it is at one side of a change.
#[derive(Default)]
pub(super) struct Side {
	pub(super) text: Text,
	pub(super) syntax: Option<Syntax>,
}

/// Which of the lines that did not change are shown.
#[derive(Clone, Copy)]
pub(super) enum Shown<'a> {
	All,
	/// Those around a change, and some others the person asked for, by their number in the old text.
	Around(&'a [Range<usize>]),
}

pub(super) struct Comparison {
	pub(super) rows: Vec<Row>,
	pub(super) added: usize,
	pub(super) removed: usize,
}

enum Item {
	Same { new: usize },
	Removed { old: usize, words: Words },
	Added { new: usize, words: Words },
	Fold { new: usize, count: usize },
}

pub(super) fn compare(old: &Side, new: &Side, shown: Shown) -> Comparison {
	let items = items(&old.text, &new.text, shown);
	let mut of_old = Colours::new(
		old,
		items.iter().filter_map(|item| match item {
			Item::Removed { old, .. } => Some(*old),
			_ => None,
		}),
	);
	let mut of_new = Colours::new(
		new,
		items.iter().filter_map(|item| match item {
			Item::Same { new } | Item::Added { new, .. } => Some(*new),
			_ => None,
		}),
	);
	let (mut added, mut removed) = (0, 0);
	let rows = items
		.into_iter()
		.map(|item| {
			let (number, change, code, words) = match item {
				Item::Same { new } => (new, LineChange::Same, of_new.line(new), Words::new()),
				Item::Added { new, words } => {
					added += 1;
					(new, LineChange::Added, of_new.line(new), words)
				}
				Item::Removed { old, words } => {
					removed += 1;
					(old, LineChange::Removed, of_old.line(old), words)
				}
				Item::Fold { new: line, count } => {
					return Row::Fold {
						count,
						inside: fold_name(new, line, count),
					};
				}
			};
			Row::Line(RowLine {
				number: number as u32 + 1,
				change,
				code,
				words,
			})
		})
		.collect();
	Comparison {
		rows,
		added,
		removed,
	}
}

/// What the line after a fold is inside of: it is what the person needs to know where they land. At
/// the end of the file, what is folded.
fn fold_name(new: &Side, line: usize, count: usize) -> String {
	let after = line + count;
	let line = if after < new.text.lines() {
		after
	} else {
		line
	};
	new.syntax
		.as_ref()
		.and_then(|syntax| syntax.inside(&new.text.text, new.text.range(line)))
		.unwrap_or_default()
}

fn items(old: &Text, new: &Text, shown: Shown) -> Vec<Item> {
	let mut input = InternedInput::default();
	input.update_before((0..old.lines()).map(|line| old.line(line)));
	input.update_after((0..new.lines()).map(|line| new.line(line)));
	let mut diff = Diff::compute(Algorithm::Histogram, &input);
	diff.postprocess_lines(&input);

	let mut items = Vec::new();
	let (mut old_at, mut new_at) = (0, 0);
	for hunk in diff.hunks() {
		let before = hunk.before.start as usize..hunk.before.end as usize;
		let after = hunk.after.start as usize..hunk.after.end as usize;
		let calm = Calm {
			old: old_at..before.start,
			new: new_at,
			after_change: !items.is_empty(),
			before_change: true,
		};
		calm.add_to(&mut items, shown);
		let removed: Vec<_> = before.clone().map(|line| old.line(line)).collect();
		let added: Vec<_> = after.clone().map(|line| new.line(line)).collect();
		let (of_removed, of_added) = changed_words(&removed, &added);
		(old_at, new_at) = (before.end, after.end);
		items.extend(
			before
				.zip(of_removed)
				.map(|(old, words)| Item::Removed { old, words }),
		);
		items.extend(
			after
				.zip(of_added)
				.map(|(new, words)| Item::Added { new, words }),
		);
	}
	let calm = Calm {
		old: old_at..old.lines(),
		new: new_at,
		after_change: !items.is_empty(),
		before_change: false,
	};
	calm.add_to(&mut items, shown);
	items
}

/// Lines that are the same on both sides.
struct Calm {
	old: Range<usize>,
	/// Where they start in the new text.
	new: usize,
	/// There is a change right before, and right after.
	after_change: bool,
	before_change: bool,
}

impl Calm {
	/// Adds its lines, and folds those that are far from any change.
	fn add_to(&self, items: &mut Vec<Item>, shown: Shown) {
		let lines = &self.old;
		let is_shown = |line: usize| match shown {
			Shown::All => true,
			Shown::Around(open) => {
				self.after_change && line < lines.start + CONTEXT
					|| self.before_change && line + CONTEXT >= lines.end
					|| open.iter().any(|range| range.contains(&line))
			}
		};
		let seen: Vec<_> = lines.clone().map(is_shown).collect();
		let mut at = 0;
		for run in seen.chunk_by(|a, b| a == b) {
			// A fold of one line takes as much room as the line.
			if run[0] || run.len() == 1 {
				items.extend((at..at + run.len()).map(|at| Item::Same { new: self.new + at }));
			} else {
				items.push(Item::Fold {
					new: self.new + at,
					count: run.len(),
				});
			}
			at += run.len();
		}
	}
}

/// The lines of the old text that are behind a fold.
pub(super) fn folded(rows: &[Row], fold: usize) -> Option<Range<usize>> {
	let Row::Fold { count, .. } = rows.get(fold)? else {
		return None;
	};
	let start = rows[..fold]
		.iter()
		.map(|row| match row {
			Row::Fold { count, .. } => *count,
			Row::Line(line) => usize::from(line.change != LineChange::Added),
		})
		.sum();
	Some(start..start + count)
}

/// The colours of the lines that are shown of a text, which are asked for in order.
struct Colours<'a> {
	text: &'a Text,
	pieces: Vec<Piece>,
	at: usize,
}

impl<'a> Colours<'a> {
	fn new(side: &'a Side, lines: impl Iterator<Item = usize>) -> Self {
		let mut pieces = Vec::new();
		if let Some(syntax) = &side.syntax {
			let mut near: Option<Range<usize>> = None;
			let mut paint = |lines: Range<usize>| {
				let bytes = side.text.starts[lines.start]..side.text.starts[lines.end];
				pieces.extend(syntax.pieces(&side.text.text, bytes));
			};
			for line in lines {
				match &mut near {
					Some(lines) if line < lines.end + NEAR => lines.end = line + 1,
					_ => {
						if let Some(lines) = near.replace(line..line + 1) {
							paint(lines);
						}
					}
				}
			}
			near.into_iter().for_each(paint);
		}
		Self {
			text: &side.text,
			pieces,
			at: 0,
		}
	}

	fn line(&mut self, line: usize) -> CodeText {
		let mut pieces = Pieces::new(&self.pieces[self.at..]);
		let code = pieces.line(&self.text.text, self.text.range(line));
		self.at = self.pieces.len() - pieces.left();
		code
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn side(path: &str, text: &str) -> Side {
		Side {
			text: Text::new(text.to_owned()),
			syntax: Syntax::of_file(path, text, None),
		}
	}

	/// The rows as a person sees them.
	fn told(comparison: &Comparison) -> Vec<String> {
		comparison
			.rows
			.iter()
			.map(|row| match row {
				Row::Fold { count, inside } => format!("... {count} {inside}"),
				Row::Line(line) => {
					let sign = match line.change {
						LineChange::Same => ' ',
						LineChange::Added => '+',
						LineChange::Removed => '-',
					};
					format!("{}{sign}{}", line.number, line.code.text)
				}
			})
			.collect()
	}

	fn function(name: &str, lines: usize) -> String {
		let body: String = (0..lines)
			.map(|line| format!("  {name}{line}();\n"))
			.collect();
		format!("function {name}() {{\n{body}}}\n")
	}

	#[test]
	fn far_lines_are_folded_and_say_where_they_lead() {
		let old = function("one", 2) + &function("two", 12);
		let new = old.replace("two9();", "two9(1);").replace("one0", "zero");
		let (old, new) = (side("a.js", &old), side("a.js", &new));
		let comparison = compare(&old, &new, Shown::Around(&[]));
		assert_eq!(
			told(&comparison),
			[
				"1 function one() {",
				"2-  one0();",
				"2+  zero();",
				"3   one1();",
				"4 }",
				"5 function two() {",
				"... 6 function two",
				"12   two6();",
				"13   two7();",
				"14   two8();",
				"15-  two9();",
				"15+  two9(1);",
				"16   two10();",
				"17   two11();",
				"18 }",
			]
		);
		assert_eq!((comparison.added, comparison.removed), (2, 2));

		assert_eq!(folded(&comparison.rows, 5), None);
		let fold = folded(&comparison.rows, 6).unwrap();
		assert_eq!(fold, 5..11);
		let open = compare(&old, &new, Shown::Around(std::slice::from_ref(&fold)));
		assert_eq!(open.rows.len(), 20);
		assert_eq!(compare(&old, &new, Shown::All).rows.len(), 20);
	}

	#[test]
	fn a_change_at_an_edge_has_context_on_one_side() {
		let old = side("a", "1\n2\n3\n4\n5\n6\n");
		let new = side("a", "1\n2\n3\n4\n5\n6\n7");
		let rows = told(&compare(&old, &new, Shown::Around(&[])));
		assert_eq!(rows, ["... 3 ", "4 4", "5 5", "6 6", "7+7"]);
		let rows = told(&compare(
			&new,
			&side("a", "2\n3\n4\n5\n6\n7"),
			Shown::Around(&[]),
		));
		assert_eq!(rows, ["1-1", "1 2", "2 3", "3 4", "... 3 "]);
	}

	#[test]
	fn a_whole_file_and_a_same_file() {
		let (none, text) = (side("a", ""), side("a", "1\r\n\n3"));
		assert_eq!(
			told(&compare(&none, &text, Shown::Around(&[]))),
			["1+1", "2+", "3+3"]
		);
		assert_eq!(
			told(&compare(&text, &none, Shown::Around(&[]))),
			["1-1", "2-", "3-3"]
		);
		let other = side("a", "1\n\n3\n");
		assert_eq!(
			told(&compare(&text, &other, Shown::Around(&[]))),
			["... 3 "]
		);
		assert!(compare(&none, &none, Shown::All).rows.is_empty());
	}

	/// The colours of a line come from the text it belongs to, read whole.
	#[test]
	fn each_side_has_its_own_colours() {
		let old = side("a.js", "/*\nlet a;\n*/\nlet b;\n");
		let new = side("a.js", "let a;\nlet b;\n");
		let rows = compare(&old, &new, Shown::Around(&[])).rows;
		let tokens: Vec<_> = rows
			.iter()
			.map(|row| match row {
				Row::Line(line) => (line.change, line.code.spans[0].token),
				Row::Fold { .. } => unreachable!(),
			})
			.collect();
		use crate::Token::{Comment, Keyword};
		assert_eq!(
			tokens,
			[
				(LineChange::Removed, Comment),
				(LineChange::Same, Keyword),
				(LineChange::Removed, Comment),
				(LineChange::Same, Keyword),
			]
		);
	}
}
