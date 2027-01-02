//! What a terminal shows, as what is not already in the other side.

use std::{collections::HashMap, io, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::terminal::{Cursor, Exit, Link, Screen, ScreenLine, Selected};

#[derive(Serialize, Deserialize)]
pub(super) struct ScreenChange {
	columns: u16,
	rows: u16,
	lines: Vec<Line>,
	cursor: Option<Cursor>,
	selection: Option<Selected>,
	links: Vec<Link>,
	scrolled: usize,
	history: usize,
	title: Option<Arc<str>>,
	exit: Option<Exit>,
	mouse: bool,
}

#[derive(Serialize, Deserialize)]
enum Line {
	/// So many as there were from that one.
	Same(u16, u16),
	New(ScreenLine),
}

impl ScreenChange {
	pub(super) fn since(before: Option<&Screen>, now: &Screen) -> Self {
		let before = before.map_or(&[][..], |before| &before.lines);
		// What is written at the end pushes the rest up: a line can be there in another row.
		let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
		for (row, line) in before.iter().enumerate() {
			places.entry(&line.text).or_default().push(row);
		}
		let mut lines = Vec::new();
		for line in &now.lines {
			if let Some(Line::Same(from, count)) = lines.last_mut()
				&& before
					.get(usize::from(*from + *count))
					.is_some_and(|known| known == line)
			{
				*count += 1;
				continue;
			}
			let known = places.get(line.text.as_str()).and_then(|rows| {
				let mut rows = rows.iter();
				rows.find(|row| before[**row] == *line)
			});
			lines.push(match known {
				Some(row) => Line::Same(*row as u16, 1),
				None => Line::New((**line).clone()),
			});
		}
		Self {
			columns: now.columns,
			rows: now.rows,
			lines,
			cursor: now.cursor,
			selection: now.selection,
			links: now.links.clone(),
			scrolled: now.scrolled,
			history: now.history,
			title: now.title.clone(),
			exit: now.exit,
			mouse: now.mouse,
		}
	}

	pub(super) fn after(self, before: Option<&Screen>) -> io::Result<Screen> {
		let before = before.map_or(&[][..], |before| &before.lines);
		let mut lines = Vec::new();
		for line in self.lines {
			match line {
				Line::Same(from, count) => {
					let from = usize::from(from);
					let known = before.get(from..from + usize::from(count));
					lines.extend_from_slice(known.ok_or(io::ErrorKind::InvalidData)?);
				}
				Line::New(line) => lines.push(Arc::new(line)),
			}
		}
		Ok(Screen {
			columns: self.columns,
			rows: self.rows,
			lines,
			cursor: self.cursor,
			selection: self.selection,
			links: self.links,
			scrolled: self.scrolled,
			history: self.history,
			title: self.title,
			exit: self.exit,
			mouse: self.mouse,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn screen(lines: &[&str]) -> Screen {
		let line = |text: &&str| {
			Arc::new(ScreenLine {
				text: (*text).into(),
				runs: Vec::new(),
			})
		};
		Screen {
			columns: 80,
			rows: lines.len() as u16,
			lines: lines.iter().map(line).collect(),
			cursor: None,
			selection: None,
			links: Vec::new(),
			scrolled: 0,
			history: 0,
			title: None,
			exit: None,
			mouse: false,
		}
	}

	#[test]
	fn a_line_that_moved_is_not_sent_again() {
		let before = screen(&["a", "b", "", "c", ""]);
		let now = screen(&["b", "", "c", "d", ""]);
		let change = ScreenChange::since(Some(&before), &now);
		assert!(matches!(
			&change.lines[..],
			[Line::Same(1, 3), Line::New(new), Line::Same(2, 1)] if new.text == "d"
		));
		let there = change.after(Some(&before)).unwrap();
		assert_eq!(there, now);
		assert!(Arc::ptr_eq(&there.lines[0], &before.lines[1]));
	}

	#[test]
	fn a_change_of_something_that_is_not_there_is_refused() {
		let change = ScreenChange::since(Some(&screen(&["a", "b"])), &screen(&["a", "b"]));
		assert!(change.after(None).is_err());
	}
}
