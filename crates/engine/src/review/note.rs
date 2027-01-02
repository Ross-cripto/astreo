use std::{cmp::Reverse, collections::HashMap, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{Changes, Fate, FileChange, LineChange, NoteId, Row};

/// With nothing around it that is the same, a line this far from where it was is taken for another
/// one that says the same.
const NEAR: i64 = 20;
/// How far to look for a line that tells where a note is.
const AROUND: usize = 6;

/// What the person says about some lines of a file. It stays with them when the code moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
	pub id: NoteId,
	pub text: String,
	/// From the project's folder, with `/`.
	pub path: String,
	/// The lines it is about, with the code they had when it was written and the number they have now.
	pub lines: Vec<NoteLine>,
	pub standing: Standing,
	/// The agent has it.
	pub sent: bool,
	/// What the agent said of it, in markdown, once it has answered.
	#[serde(default)]
	pub answer: Option<String>,
	/// What was said about these lines before this note, from the first.
	#[serde(default)]
	pub earlier: Vec<Exchange>,
	above: Option<Mark>,
	below: Option<Mark>,
}

/// A note that the agent answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
	pub said: String,
	pub answered: String,
}

/// The exchanges that go with a note that is written under others.
const MOST_EARLIER: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteLine {
	/// In the file as it is now or, for a removed line, as it was.
	pub number: u32,
	pub removed: bool,
	pub code: String,
	/// It is still there.
	pub here: bool,
}

/// Whether the lines of a note are where the person can see them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
	/// At least one of them.
	Here,
	/// They can be behind a fold, or their file is still being read.
	Hidden,
	Gone,
}

/// A line close to those of a note, which tells them from others that say the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
	/// From the first line of the note, or from the last.
	away: i64,
	code: String,
}

/// The lines of one side of a file, by their number.
type Side<'a> = HashMap<i64, &'a str>;

impl Note {
	/// A note about some rows of a file. There is none without a line of code in them.
	pub fn new(
		file: &FileChange,
		rows: impl IntoIterator<Item = usize>,
		text: String,
	) -> Option<Self> {
		let lines: Vec<NoteLine> = rows
			.into_iter()
			.filter_map(|row| match file.rows.get(row)? {
				Row::Line(line) => Some(NoteLine {
					number: line.number,
					removed: line.change == LineChange::Removed,
					code: line.code.text.to_string(),
					here: true,
				}),
				Row::Fold { .. } => None,
			})
			.collect();
		if lines.is_empty() {
			return None;
		}
		let mut note = Self {
			id: NoteId(0),
			text,
			path: file.path.clone(),
			lines,
			standing: Standing::Here,
			sent: false,
			answer: None,
			earlier: Vec::new(),
			above: None,
			below: None,
		};
		note.look_around(file);
		Some(note)
	}

	/// A new one on the same lines, still without words, that takes along what was said in this one.
	pub fn reply(&self) -> Self {
		let mut earlier = self.earlier.clone();
		if let Some(answered) = self.answer.clone() {
			earlier.push(Exchange {
				said: self.text.clone(),
				answered,
			});
		}
		earlier.drain(..earlier.len().saturating_sub(MOST_EARLIER));
		Self {
			id: NoteId(0),
			text: String::new(),
			sent: false,
			answer: None,
			earlier,
			..self.clone()
		}
	}

	/// The agent has it and did not answer, and there are no lines to show it under.
	pub(super) fn is_over(&self) -> bool {
		self.sent && self.standing == Standing::Gone && self.answer.is_none()
	}

	/// The first line and the last that are there. When they are all gone, those that it had.
	pub fn span(&self) -> (u32, u32) {
		let gone = self.standing != Standing::Here;
		// A removed line is counted in another file, so it only says where a note is by itself.
		let removed = !self
			.lines
			.iter()
			.any(|line| !line.removed && (gone || line.here));
		let numbers = self
			.lines
			.iter()
			.filter(|line| line.removed == removed && (gone || line.here))
			.map(|line| line.number);
		let (first, last) = (numbers.clone().min(), numbers.max());
		(first.unwrap_or(1), last.unwrap_or(1))
	}

	/// Whether it is about this line.
	pub fn is_about(&self, number: u32, change: LineChange) -> bool {
		let removed = change == LineChange::Removed;
		self.lines
			.iter()
			.any(|line| line.here && line.number == number && line.removed == removed)
	}

	/// Finds its lines in what the task has changed by now.
	pub fn follow(&mut self, changes: &Changes) {
		let Some(file) = self.file(changes) else {
			self.lose(Standing::Gone);
			return;
		};
		self.path.clone_from(&file.path);
		if file.rows.is_empty() {
			self.lose(Standing::Hidden);
			return;
		}
		let (new, old) = sides(file);
		// The lines that are in the file now say where it is. Those that were removed go with them.
		let in_new = self.place(false, &new);
		let in_old = self.place(true, &old);
		if in_new || in_old {
			self.standing = Standing::Here;
			self.look_around(file);
		} else if self.fold(file).is_some() {
			self.lose(Standing::Hidden);
		} else {
			self.lose(Standing::Gone);
		}
	}

	/// The row of the fold that its lines would be behind.
	pub fn fold(&self, file: &FileChange) -> Option<usize> {
		let line = self.lines.first()?;
		file.rows
			.iter()
			.zip(file.numbers())
			.position(|(row, numbers)| {
				let Row::Fold { count, .. } = row else {
					return false;
				};
				let first = if line.removed {
					numbers.old
				} else {
					numbers.new
				};
				first.is_some_and(|first| {
					(first..first.saturating_add(*count as u32)).contains(&line.number)
				})
			})
	}

	/// Its file, which can have another name by now.
	fn file<'a>(&self, changes: &'a Changes) -> Option<&'a Arc<FileChange>> {
		let named = changes.files.iter().find(|file| file.path == self.path);
		named.or_else(|| {
			changes
				.files
				.iter()
				.find(|file| matches!(&file.fate, Fate::Renamed { from } if *from == self.path))
		})
	}

	fn lose(&mut self, standing: Standing) {
		self.standing = standing;
		for line in &mut self.lines {
			line.here = false;
		}
	}

	/// Gives its lines of one side their number of now. False when there is none of them.
	fn place(&mut self, removed: bool, side: &Side) -> bool {
		let wanted: Vec<(i64, String)> = self
			.lines
			.iter()
			.filter(|line| line.removed == removed)
			.map(|line| (i64::from(line.number), line.code.clone()))
			.collect();
		let first = wanted.iter().map(|(number, _)| *number).min();
		let last = wanted.iter().map(|(number, _)| *number).max();
		// What is around was written down from the file as it is, unless all of its lines are of before.
		let marked = !removed || self.lines.iter().all(|line| line.removed);
		let marks: Vec<(i64, &str)> = [(&self.above, first), (&self.below, last)]
			.into_iter()
			.filter(|_| marked)
			.filter_map(|(mark, from)| {
				let mark = mark.as_ref()?;
				Some((from? + mark.away, mark.code.as_str()))
			})
			.collect();
		let mut found = find(&wanted, &marks, side).into_iter();
		for line in self.lines.iter_mut().filter(|line| line.removed == removed) {
			line.here = false;
			if let Some((number, here)) = found.next() {
				line.number = u32::try_from(number.max(1)).unwrap_or(line.number);
				line.here = here;
			}
		}
		self.lines
			.iter()
			.any(|line| line.removed == removed && line.here)
	}

	/// Writes down what is around its lines, to find them the next time.
	fn look_around(&mut self, file: &FileChange) {
		let (new, old) = sides(file);
		let removed = !self.lines.iter().any(|line| line.here && !line.removed);
		let side = if removed { old } else { new };
		let numbers = self
			.lines
			.iter()
			.filter(|line| line.here && line.removed == removed)
			.map(|line| i64::from(line.number));
		let (Some(first), Some(last)) = (numbers.clone().min(), numbers.max()) else {
			return;
		};
		let mark = |from: i64, step: i64| {
			(1..=AROUND as i64)
				.map(|away| away * step)
				.find_map(|away| {
					let code = side.get(&(from + away)).filter(|code| tells(code))?;
					Some(Mark {
						away,
						code: (*code).to_owned(),
					})
				})
		};
		(self.above, self.below) = (mark(first, -1), mark(last, 1));
	}
}

/// The lines of a file as it is, and as it was.
fn sides(file: &FileChange) -> (Side<'_>, Side<'_>) {
	let (mut new, mut old) = (Side::new(), Side::new());
	for (row, numbers) in file.rows.iter().zip(file.numbers()) {
		let Row::Line(line) = row else {
			continue;
		};
		let code = line.code.text.trim_end();
		if let Some(number) = numbers.new {
			new.insert(i64::from(number), code);
		}
		if let Some(number) = numbers.old {
			old.insert(i64::from(number), code);
		}
	}
	(new, old)
}

/// Whether a line says enough to know it among others. `}` does not.
fn tells(code: &str) -> bool {
	code.chars().filter(|c| c.is_alphanumeric()).count() >= 3
}

/// Where some lines are in `side`, and whether each is there. Empty when none is.
fn find(wanted: &[(i64, String)], marks: &[(i64, &str)], side: &Side) -> Vec<(i64, bool)> {
	let is_at = |number: i64, code: &str| {
		side.get(&number)
			.is_some_and(|there| *there == code.trim_end())
	};
	let told = wanted.iter().filter(|(_, code)| tells(code)).count();
	let clues = || wanted.iter().filter(|(_, code)| told == 0 || tells(code));
	// All of it can have moved as far as any line that says the same.
	let mut moves: Vec<i64> = side
		.iter()
		.flat_map(|(number, there)| {
			clues()
				.filter(|(_, code)| *there == code.trim_end())
				.map(move |(was, _)| number - was)
		})
		.collect();
	moves.sort_by_key(|by| (by.abs(), *by));
	moves.dedup();
	let best = moves
		.into_iter()
		.filter_map(|by| {
			let at = |(was, code): &(i64, String)| is_at(was + by, code);
			let same = wanted.iter().filter(|line| at(line)).count();
			let around = marks
				.iter()
				.filter(|(was, code)| is_at(was + by, code))
				.count();
			let whole = same == wanted.len();
			// The same line, alone, can be in the next function too.
			let sure =
				around > 0 || marks.is_empty() || (whole && (told > 1 || (told > 0 && by == 0)));
			sure.then_some((by, (same, around, Reverse(by.abs()))))
		})
		.max_by_key(|(_, worth)| *worth);
	let Some((by, _)) = best else {
		return Vec::new();
	};
	let mut last = i64::MIN;
	wanted
		.iter()
		.map(|(was, code)| {
			let expected = was + by;
			if is_at(expected, code) {
				last = expected;
				return (expected, true);
			}
			// Something was written between the lines of the note.
			let near = (1..=NEAR)
				.flat_map(|away| [expected - away, expected + away])
				.find(|number| tells(code) && *number > last && is_at(*number, code));
			if let Some(number) = near {
				last = number;
			}
			(near.unwrap_or(expected), near.is_some())
		})
		.collect()
}
