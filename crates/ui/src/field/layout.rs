//! Where everything is. Only the lines that are seen, or that the caret goes through, are shaped.

use std::{cell::OnceCell, ops::Range};

use gpui::{Pixels, px};

use super::{
	content::{Content, Mention},
	model::Call,
	shape::{Bidi, Cell, Inline, Shaped, Shaper},
};

pub(super) const CARET_WIDTH: Pixels = px(1.5);

/// A line of the text, which takes one row or more.
struct Line {
	text: String,
	/// Where the mentions are in the line, and how wide each one is.
	mentions: Vec<(usize, Pixels)>,
	call: Option<Range<usize>>,
	bidi: OnceCell<Option<Bidi>>,
	rows: OnceCell<Vec<Row>>,
}

struct Row {
	range: Range<usize>,
	shaped: OnceCell<Shaped>,
	cells: OnceCell<Vec<Cell>>,
}

/// A row, by its line and its place in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct RowIx {
	pub line: usize,
	pub row: usize,
}

/// How a field lays its text out.
#[derive(Clone, PartialEq)]
pub(super) struct Form {
	pub shaper: Shaper,
	pub width: Pixels,
	pub row_height: Pixels,
	pub wraps: bool,
	pub is_centered: bool,
}

pub(super) struct Layout {
	form: Form,
	lines: Vec<Line>,
	/// The offset in the text where each line starts.
	starts: Vec<usize>,
	synced: Option<(u64, Option<Call>)>,
	/// The line at the top of what is seen, and how much of it is above.
	top: (usize, Pixels),
	/// How much of the only row is at the left of what is seen, when it doesn't wrap.
	left: Pixels,
}

impl Layout {
	pub fn new(form: Form) -> Self {
		Self {
			form,
			lines: Vec::new(),
			starts: Vec::new(),
			synced: None,
			top: (0, px(0.)),
			left: px(0.),
		}
	}

	pub fn form(&self) -> &Form {
		&self.form
	}

	/// Keeps the same text at the top of what is seen.
	pub fn set_form(&mut self, form: Form) {
		if self.form == form {
			return;
		}
		let is_same_type = self.form.shaper == form.shaper && self.form.wraps == form.wraps;
		if is_same_type && self.form.width == form.width && self.form.row_height == form.row_height
		{
			self.form = form;
			return;
		}
		let top = (self.top != (0, px(0.))).then(|| {
			let row = (self.top.1 / self.form.row_height) as usize;
			let row = row.min(self.rows(self.top.0).len() - 1);
			self.range(RowIx {
				line: self.top.0,
				row,
			})
			.start
		});
		if !is_same_type {
			self.synced = None;
		}
		self.form = form;
		for line in &mut self.lines {
			line.rows.take();
		}
		if let Some(top) = top {
			let row = self.row_of(top, false);
			self.top = (row.line, self.form.row_height * row.row as f32);
		}
	}

	/// Takes in what the text is now, and keeps what was known of the lines that are the same.
	pub fn sync(
		&mut self,
		content: &Content,
		revision: u64,
		call: Option<Call>,
		width_of: impl Fn(&Mention) -> Pixels,
	) {
		let is_synced = self
			.synced
			.as_ref()
			.is_some_and(|(synced, synced_call)| *synced == revision && *synced_call == call);
		if is_synced {
			return;
		}
		let is_new_type = self.synced.is_none();
		let text = content.text();
		let mut starts = Vec::with_capacity(self.starts.len() + 1);
		starts.push(0);
		starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
		let range = |ix: usize| {
			let end = starts.get(ix + 1).map_or(text.len(), |next| next - 1);
			starts[ix]..end
		};
		let line = |ix: usize| {
			let range = range(ix);
			let call = call.as_ref().map(|call| &call.range);
			Line {
				text: text[range.clone()].to_owned(),
				mentions: content
					.mentions_in(&range)
					.iter()
					.map(|(at, mention)| (at - range.start, width_of(mention)))
					.collect(),
				call: call
					.filter(|call| range.start <= call.start && call.end <= range.end)
					.map(|call| call.start - range.start..call.end - range.start),
				bidi: OnceCell::new(),
				rows: OnceCell::new(),
			}
		};
		let is_same = |old: &Line, ix: usize| {
			let range = range(ix);
			let has_call = call
				.as_ref()
				.is_some_and(|call| range.contains(&call.range.start));
			if old.text != text[range.clone()] {
				return false;
			}
			if old.mentions.is_empty() && old.call.is_none() && !has_call {
				return content.mentions_in(&range).is_empty();
			}
			let new = line(ix);
			old.mentions == new.mentions && old.call == new.call
		};
		let count = starts.len();
		let (mut before, mut after) = (0, 0);
		if !is_new_type {
			let shared = count.min(self.lines.len());
			while before < shared && is_same(&self.lines[before], before) {
				before += 1;
			}
			while after < shared - before
				&& is_same(&self.lines[self.lines.len() - 1 - after], count - 1 - after)
			{
				after += 1;
			}
		}
		let old_count = self.lines.len();
		self.lines
			.splice(before..old_count - after, (before..count - after).map(line));
		if self.top.0 >= before && old_count > 0 {
			if self.top.0 >= old_count - after {
				self.top.0 = self.top.0 + count - old_count;
			} else if self.top.0 >= count - after {
				self.top = (count - 1, px(0.));
			}
		}
		self.starts = starts;
		self.synced = Some((revision, call));
	}

	fn bidi(&self, line: usize) -> Option<&Bidi> {
		let line = &self.lines[line];
		line.bidi.get_or_init(|| Bidi::of(&line.text)).as_ref()
	}

	pub fn len(&self) -> usize {
		self.starts.last().map_or(0, |start| {
			start + self.lines[self.lines.len() - 1].text.len()
		})
	}

	pub fn is_rtl(&self, at: usize) -> bool {
		let line = self.starts.partition_point(|start| *start <= at) - 1;
		self.bidi(line).is_some_and(|bidi| bidi.is_rtl)
	}

	/// A mention wider than the field is cut.
	fn fit(&self, width: Pixels) -> Pixels {
		if self.form.wraps && self.form.width > px(0.) {
			width.min(self.form.width)
		} else {
			width
		}
	}

	fn shape(&self, line: usize, range: Range<usize>) -> Shaped {
		let base_is_rtl = self.bidi(line).map(|bidi| bidi.is_rtl);
		let line = &self.lines[line];
		let mentions: Vec<_> = line
			.mentions
			.iter()
			.filter(|(at, _)| range.contains(at))
			.map(|(at, width)| (at - range.start, self.fit(*width)))
			.collect();
		let call = line
			.call
			.as_ref()
			.filter(|call| call.start < range.end && range.start < call.end)
			.map(|call| {
				call.start.saturating_sub(range.start)..call.end.min(range.end) - range.start
			});
		self.form.shaper.shape(
			&line.text[range],
			Inline {
				mentions: &mentions,
				call: call.as_ref(),
				base_is_rtl,
			},
		)
	}

	fn rows(&self, line: usize) -> &[Row] {
		self.lines[line].rows.get_or_init(|| {
			let text = &self.lines[line].text;
			let row = |range: Range<usize>| Row {
				range,
				shaped: OnceCell::new(),
				cells: OnceCell::new(),
			};
			if !self.form.wraps || self.form.width <= px(0.) || text.is_empty() {
				return vec![row(0..text.len())];
			}
			let whole = self.shape(line, 0..text.len());
			let starts = whole.row_starts(text, self.form.width);
			if starts.len() == 1 {
				let only = row(0..text.len());
				_ = only.shaped.set(whole);
				return vec![only];
			}
			let ends = starts.iter().skip(1).copied().chain([text.len()]);
			starts
				.iter()
				.zip(ends)
				.map(|(start, end)| row(*start..end))
				.collect()
		})
	}

	pub fn shaped(&self, ix: RowIx) -> &Shaped {
		let row = &self.rows(ix.line)[ix.row];
		row.shaped
			.get_or_init(|| self.shape(ix.line, row.range.clone()))
	}

	fn cells(&self, ix: RowIx) -> &[Cell] {
		let row = &self.rows(ix.line)[ix.row];
		row.cells.get_or_init(|| {
			self.shaped(ix).cells(
				&self.lines[ix.line].text[row.range.clone()],
				self.bidi(ix.line),
				row.range.start,
			)
		})
	}

	/// What part of the text is in a row.
	pub fn range(&self, ix: RowIx) -> Range<usize> {
		let start = self.starts[ix.line];
		let row = &self.rows(ix.line)[ix.row].range;
		start + row.start..start + row.end
	}

	/// The row an offset is in. Where a line wraps, the same offset is the end of a row and the
	/// start of the next: `at_end` says which one.
	pub fn row_of(&self, at: usize, at_end: bool) -> RowIx {
		let line = self.starts.partition_point(|start| *start <= at) - 1;
		let at = at - self.starts[line];
		let rows = self.rows(line);
		let mut row = rows.partition_point(|row| row.range.start <= at) - 1;
		if at_end && row > 0 && rows[row].range.start == at {
			row -= 1;
		}
		RowIx { line, row }
	}

	pub fn above(&self, ix: RowIx) -> Option<RowIx> {
		if ix.row > 0 {
			return Some(RowIx {
				row: ix.row - 1,
				..ix
			});
		}
		let line = ix.line.checked_sub(1)?;
		Some(RowIx {
			line,
			row: self.rows(line).len() - 1,
		})
	}

	pub fn below(&self, ix: RowIx) -> Option<RowIx> {
		if ix.row + 1 < self.rows(ix.line).len() {
			return Some(RowIx {
				row: ix.row + 1,
				..ix
			});
		}
		(ix.line + 1 < self.lines.len()).then_some(RowIx {
			line: ix.line + 1,
			row: 0,
		})
	}

	/// Where a row starts to paint, from the left of the field.
	pub fn lead(&self, ix: RowIx) -> Pixels {
		let width = self.shaped(ix).line.width;
		let free = self.form.width - width;
		if !self.form.wraps && free < px(0.) {
			return -self.left;
		}
		if self.form.is_centered {
			return (free / 2.).max(px(0.));
		}
		match self.bidi(ix.line) {
			Some(bidi) if bidi.is_rtl => free,
			_ => px(0.),
		}
	}

	/// Where the caret goes in a row, from the left of the field.
	pub fn x_of(&self, ix: RowIx, at: usize) -> Pixels {
		let at = at - self.range(ix).start;
		let cells = self.cells(ix);
		let x = if let Some(cell) = cells.iter().find(|cell| at < cell.end) {
			if cell.is_rtl { cell.right } else { cell.left }
		} else if let Some(cell) = cells.last() {
			if cell.is_rtl { cell.left } else { cell.right }
		} else {
			px(0.)
		};
		self.lead(ix) + x
	}

	/// The offset nearest to a place in a row.
	pub fn offset_at(&self, ix: RowIx, x: Pixels) -> usize {
		let x = x - self.lead(ix);
		let start = self.range(ix).start;
		let away = |cell: &Cell| (cell.left - x).max(x - cell.right).max(px(0.));
		let nearest = self.cells(ix).iter().min_by(|a, b| {
			away(a)
				.partial_cmp(&away(b))
				.unwrap_or(std::cmp::Ordering::Equal)
		});
		let Some(cell) = nearest else {
			return start;
		};
		let is_left = x < (cell.left + cell.right) / 2.;
		start
			+ if is_left == cell.is_rtl {
				cell.end
			} else {
				cell.start
			}
	}

	/// The stretches of a row that a range covers, from the left of the field.
	pub fn spans(&self, ix: RowIx, range: &Range<usize>) -> Vec<Range<Pixels>> {
		let row = self.range(ix);
		let lead = self.lead(ix);
		let mut covered: Vec<_> = self
			.cells(ix)
			.iter()
			.filter(|cell| range.start < row.start + cell.end && row.start + cell.start < range.end)
			.map(|cell| lead + cell.left..lead + cell.right)
			.collect();
		covered.sort_by(|a, b| {
			a.start
				.partial_cmp(&b.start)
				.unwrap_or(std::cmp::Ordering::Equal)
		});
		covered.dedup_by(|next, span| {
			let touches = next.start <= span.end + px(0.5);
			if touches {
				span.end = span.end.max(next.end);
			}
			touches
		});
		covered
	}

	/// How many rows the text takes, counting no more than `most`.
	pub fn count_rows(&self, most: usize) -> usize {
		let mut count = 0;
		for line in 0..self.lines.len() {
			if count >= most {
				break;
			}
			count += self.rows(line).len();
		}
		count.min(most)
	}

	fn height_of(&self, line: usize) -> Pixels {
		self.form.row_height * self.rows(line).len() as f32
	}

	/// The rows that are seen and how far each one is from the top of the field.
	pub fn seen(&self, height: Pixels) -> Vec<(RowIx, Pixels)> {
		let mut seen = Vec::new();
		let mut y = -self.top.1;
		'lines: for line in self.top.0..self.lines.len() {
			for row in 0..self.rows(line).len() {
				if y >= height {
					break 'lines;
				}
				if y + self.form.row_height > px(0.) {
					seen.push((RowIx { line, row }, y));
				}
				y += self.form.row_height;
			}
		}
		seen
	}

	/// How far a row is from the top of the field. One that isn't seen is right above or below.
	pub fn y_of(&self, ix: RowIx, height: Pixels) -> Pixels {
		let seen = self.seen(height);
		let Some((first, y)) = seen.first() else {
			return px(0.);
		};
		match seen.iter().find(|(seen, _)| *seen == ix) {
			Some((_, y)) => *y,
			None if ix < *first => *y - self.form.row_height,
			None => height,
		}
	}

	/// The row at some distance from the top of the field, or the nearest that is seen.
	pub fn row_at(&self, y: Pixels, height: Pixels) -> RowIx {
		let seen = self.seen(height);
		let below = seen.partition_point(|(_, top)| *top <= y);
		seen.get(below.saturating_sub(1))
			.map_or_else(RowIx::default, |(ix, _)| *ix)
	}

	/// The top that leaves `height` between it and a place in a line.
	fn top_before(
		&self,
		mut line: usize,
		mut inside: Pixels,
		mut height: Pixels,
	) -> (usize, Pixels) {
		while height > inside {
			if line == 0 {
				return (0, px(0.));
			}
			height -= inside;
			line -= 1;
			inside = self.height_of(line);
		}
		(line, inside - height)
	}

	fn last_top(&self, height: Pixels) -> (usize, Pixels) {
		let last = self.lines.len() - 1;
		self.top_before(last, self.height_of(last), height)
	}

	/// Leaves no empty room under the last row.
	pub fn settle(&mut self, height: Pixels) {
		let last = self.last_top(height);
		if self.top > last {
			self.top = last;
		}
	}

	/// Whether there is text above or below what is seen.
	pub fn scrolls(&self, height: Pixels) -> bool {
		self.last_top(height) != (0, px(0.))
	}

	pub fn scroll(&mut self, by: Pixels, height: Pixels) -> bool {
		let before = self.top;
		let mut inside = self.top.1 + by;
		if inside < px(0.) {
			self.top = self.top_before(self.top.0, px(0.), -inside);
		} else {
			let mut line = self.top.0;
			while line + 1 < self.lines.len() && inside >= self.height_of(line) {
				inside -= self.height_of(line);
				line += 1;
			}
			self.top = (line, inside);
			self.settle(height);
		}
		self.top != before
	}

	pub fn scroll_to_start(&mut self) -> bool {
		let before = (self.top, self.left);
		self.top = (0, px(0.));
		self.left = px(0.);
		(self.top, self.left) != before
	}

	pub fn scroll_to_end(&mut self, height: Pixels) -> bool {
		let before = self.top;
		self.top = self.last_top(height);
		self.top != before
	}

	pub fn is_scrolled_sideways(&self) -> bool {
		self.last_left() > px(0.)
	}

	pub fn scroll_sideways(&mut self, by: Pixels) -> bool {
		let before = self.left;
		self.left = (self.left + by).clamp(px(0.), self.last_left());
		self.left != before
	}

	fn last_left(&self) -> Pixels {
		if self.form.wraps {
			return px(0.);
		}
		let width = self.shaped(RowIx::default()).line.width;
		if width <= self.form.width {
			return px(0.);
		}
		width + CARET_WIDTH - self.form.width
	}

	/// Scrolls as little as needed to see the caret.
	pub fn reveal(&mut self, ix: RowIx, at: usize, height: Pixels) {
		self.settle(height);
		let inside = self.form.row_height * ix.row as f32;
		if (ix.line, inside) < self.top {
			self.top = (ix.line, inside);
		} else {
			let lowest = self.top_before(ix.line, inside + self.form.row_height, height);
			if self.top < lowest {
				self.top = lowest;
			}
		}
		self.left = self.left.clamp(px(0.), self.last_left());
		let x = self.x_of(ix, at);
		if self.last_left() > px(0.) {
			let over = (x + CARET_WIDTH - self.form.width).max(px(0.)) + x.min(px(0.));
			self.left = (self.left + over).clamp(px(0.), self.last_left());
		}
	}

	/// The share of the text above what is seen and the share that is seen, from 0 to 1. Lines
	/// that were never seen count as what they probably take.
	pub fn progress(&self, height: Pixels) -> (f32, f32) {
		let per_row = (self.form.width / (self.form.shaper.size * 0.5)).max(1.);
		let rows = |line: &Line| match line.rows.get() {
			Some(rows) => rows.len() as f32,
			None => (line.text.len() as f32 / per_row).ceil().max(1.),
		};
		let above: f32 = self.lines[..self.top.0].iter().map(rows).sum();
		let below: f32 = self.lines[self.top.0..].iter().map(rows).sum();
		let total = above + below;
		let above = above + self.top.1 / self.form.row_height;
		(
			above / total,
			(height / self.form.row_height / total).min(1.),
		)
	}

	/// Every row that was laid out, and the lines that weren't as one row, for a screen reader.
	pub fn all_rows(&self) -> impl Iterator<Item = (Range<usize>, Option<RowIx>)> {
		self.lines.iter().enumerate().flat_map(move |(line, text)| {
			let count = text.rows.get().map_or(1, Vec::len);
			(0..count).map(move |row| match text.rows.get() {
				Some(_) => {
					let ix = RowIx { line, row };
					(self.range(ix), Some(ix))
				}
				None => {
					let start = self.starts[line];
					(start..start + text.text.len(), None)
				}
			})
		})
	}

	/// How wide each character of a row is, and where it starts.
	pub fn characters(&self, ix: RowIx) -> &[Cell] {
		self.cells(ix)
	}

	#[cfg(test)]
	pub fn count_laid_out(&self) -> usize {
		self.lines
			.iter()
			.filter(|line| line.rows.get().is_some())
			.count()
	}
}
