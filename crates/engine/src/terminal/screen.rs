//! The picture of what a terminal shows.

use std::{ops::Range, sync::Arc};

use alacritty_terminal::{
	Term,
	event::EventListener,
	grid::Dimensions,
	index::{Column, Line, Point},
	term::{
		TermMode,
		cell::{Cell, Flags},
	},
	vte::ansi,
};
use serde::{Deserialize, Serialize};

use super::links;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Color {
	/// The ground's or the text's own, by where it is used.
	#[default]
	Default,
	/// The 16 every program can name: black, red, green, yellow, blue, magenta, cyan, white, then
	/// their bright ones.
	Named(u8),
	/// One of the 256, from the 17th on.
	Indexed(u8),
	Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Attrs {
	pub bold: bool,
	pub dim: bool,
	pub italic: bool,
	pub underline: bool,
	/// The underline is a wave.
	pub curly: bool,
	pub strikeout: bool,
	/// Text and ground change places.
	pub inverse: bool,
}

/// A piece of a line with one look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenRun {
	pub column: u16,
	/// How many cells it covers. It is either one character per cell, or a single character that
	/// is wide or carries marks.
	pub cells: u16,
	/// Where its text is in the line's.
	pub text: Range<usize>,
	pub foreground: Color,
	pub background: Color,
	pub attrs: Attrs,
}

/// A visible line. Trailing blank cells with nothing to paint are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenLine {
	pub text: String,
	pub runs: Vec<ScreenRun>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorShape {
	Block,
	Underline,
	Beam,
	Hollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
	pub column: u16,
	pub row: u16,
	/// Two on a wide character.
	pub cells: u16,
	pub shape: CursorShape,
}

/// What is selected of the visible screen, ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selected {
	pub start: (u16, u16),
	/// Column and row.
	pub end: (u16, u16),
	/// The same columns on every row.
	pub block: bool,
}

/// Cells of one row that belong to a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkSpan {
	pub row: u16,
	pub start: u16,
	/// Past the last.
	pub end: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
	/// `http`, `https` or `mailto`, written by a program: show it before following it.
	pub url: Arc<str>,
	pub spans: Vec<LinkSpan>,
}

/// How the command ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
	Code(i32),
	Signal(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
	pub columns: u16,
	pub rows: u16,
	/// One per row. A line that did not change is the same `Arc` as in the screen before.
	pub lines: Vec<Arc<ScreenLine>>,
	/// Nothing when the program hid it or it is scrolled out of sight.
	pub cursor: Option<Cursor>,
	pub selection: Option<Selected>,
	pub links: Vec<Link>,
	/// Lines between the bottom and what is seen.
	pub scrolled: usize,
	/// Lines kept above the screen.
	pub history: usize,
	pub title: Option<Arc<str>>,
	pub exit: Option<Exit>,
	/// The program wants the mouse.
	pub mouse: bool,
}

pub(super) fn capture<T: EventListener>(
	term: &Term<T>,
	title: Option<Arc<str>>,
	exit: Option<Exit>,
	before: Option<&Screen>,
) -> Screen {
	let grid = term.grid();
	let (columns, rows) = (grid.columns(), grid.screen_lines());
	let offset = grid.display_offset();
	let mode = *term.mode();

	let lines = (0..rows)
		.map(|row| {
			let line = line(&grid[Line(row as i32 - offset as i32)][..]);
			match before.and_then(|screen| screen.lines.get(row)) {
				Some(old) if **old == line => old.clone(),
				_ => Arc::new(line),
			}
		})
		.collect();

	let cursor = (mode.contains(TermMode::SHOW_CURSOR) && exit.is_none())
		.then(|| {
			let mut point = grid.cursor.point;
			if grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) && point.column.0 > 0 {
				point.column -= 1;
			}
			let row = usize::try_from(point.line.0 + offset as i32).ok()?;
			let shape = match term.cursor_style().shape {
				ansi::CursorShape::Block => CursorShape::Block,
				ansi::CursorShape::Underline => CursorShape::Underline,
				ansi::CursorShape::Beam => CursorShape::Beam,
				ansi::CursorShape::HollowBlock => CursorShape::Hollow,
				ansi::CursorShape::Hidden => return None,
			};
			(row < rows).then_some(Cursor {
				column: point.column.0 as u16,
				row: row as u16,
				cells: if grid[point].flags.contains(Flags::WIDE_CHAR) {
					2
				} else {
					1
				},
				shape,
			})
		})
		.flatten();

	let selection = term
		.selection
		.as_ref()
		.and_then(|selection| selection.to_range(term))
		.and_then(|range| {
			let view = |point: Point| point.line.0 + offset as i32;
			let (top, bottom) = (view(range.start), view(range.end));
			if bottom < 0 || top >= rows as i32 {
				return None;
			}
			let start = match (top < 0, range.is_block) {
				(true, false) => (0, 0),
				_ => (range.start.column.0 as u16, top.max(0) as u16),
			};
			let last = rows as i32 - 1;
			let end = match (bottom > last, range.is_block) {
				(true, false) => (columns as u16 - 1, last as u16),
				_ => (range.end.column.0 as u16, bottom.min(last) as u16),
			};
			Some(Selected {
				start,
				end,
				block: range.is_block,
			})
		});

	Screen {
		columns: columns as u16,
		rows: rows as u16,
		lines,
		cursor,
		selection,
		links: links::find(term),
		scrolled: offset,
		history: grid.history_size(),
		title,
		exit,
		mouse: mode.intersects(TermMode::MOUSE_MODE),
	}
}

fn line(cells: &[Cell]) -> ScreenLine {
	let blank = |cell: &Cell| {
		matches!(cell.c, ' ' | '\t')
			&& cell.bg == ansi::Color::Named(ansi::NamedColor::Background)
			&& !cell
				.flags
				.intersects(Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
			&& cell.zerowidth().is_none()
	};
	let length = cells
		.iter()
		.rposition(|cell| !blank(cell))
		.map_or(0, |last| last + 1);

	let mut line = ScreenLine::default();
	// Whether the last run still takes characters.
	let mut open = false;
	for (column, cell) in cells[..length].iter().enumerate() {
		if cell
			.flags
			.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
		{
			open = false;
			continue;
		}
		let flags = cell.flags;
		let attrs = Attrs {
			bold: flags.contains(Flags::BOLD),
			dim: flags.contains(Flags::DIM),
			italic: flags.contains(Flags::ITALIC),
			underline: flags.intersects(Flags::ALL_UNDERLINES),
			curly: flags.contains(Flags::UNDERCURL),
			strikeout: flags.contains(Flags::STRIKEOUT),
			inverse: flags.contains(Flags::INVERSE),
		};
		let (foreground, background) = (color(cell.fg), color(cell.bg));
		let wide = flags.contains(Flags::WIDE_CHAR);
		let marks = cell.zerowidth();
		let alone = wide || marks.is_some();

		let start = line.text.len();
		line.text.push(match cell.c {
			_ if flags.contains(Flags::HIDDEN) => ' ',
			c if c.is_control() => ' ',
			c => c,
		});
		line.text.extend(marks.into_iter().flatten());
		let cells = if wide { 2 } else { 1 };
		match line.runs.last_mut() {
			Some(run)
				if open
					&& !alone
					&& run.foreground == foreground
					&& run.background == background
					&& run.attrs == attrs =>
			{
				run.cells += cells;
				run.text.end = line.text.len();
			}
			_ => line.runs.push(ScreenRun {
				column: column as u16,
				cells,
				text: start..line.text.len(),
				foreground,
				background,
				attrs,
			}),
		}
		open = !alone;
	}
	line
}

fn color(color: ansi::Color) -> Color {
	use ansi::NamedColor as Name;
	match color {
		ansi::Color::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
		ansi::Color::Indexed(index @ 0..16) => Color::Named(index),
		ansi::Color::Indexed(index) => Color::Indexed(index),
		ansi::Color::Named(name) => match name {
			_ if (name as usize) < 16 => Color::Named(name as u8),
			Name::DimBlack
			| Name::DimRed
			| Name::DimGreen
			| Name::DimYellow
			| Name::DimBlue
			| Name::DimMagenta
			| Name::DimCyan
			| Name::DimWhite => Color::Named((name as usize - Name::DimBlack as usize) as u8),
			_ => Color::Default,
		},
	}
}

/// The text of a row of the grid, history included, and whether it goes on in the next.
pub(super) fn row_cells<T>(
	term: &Term<T>,
	line: Line,
) -> (impl Iterator<Item = (Column, &Cell)>, bool) {
	let grid = term.grid();
	let row = &grid[line];
	let wraps = row[Column(grid.columns() - 1)]
		.flags
		.contains(Flags::WRAPLINE);
	(
		(0..grid.columns()).map(move |column| (Column(column), &row[Column(column)])),
		wraps,
	)
}
