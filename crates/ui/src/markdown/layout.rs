//! Where everything goes: each row is shaped by the text system at the width there is.

use std::{collections::HashMap, ops::Range, sync::Arc};

use gpui::{
	Font, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString, StrikethroughStyle, TextRun,
	TextStyle, TextWrap, UnderlineStyle, Window, WrappedLine, point, px,
};
use pulldown_cmark::Alignment;
use smallvec::SmallVec;

use super::parse::{Kind, Row};
use crate::{
	Theme, Token,
	code_look::{code_font, code_scale, code_size},
	markdown::links::Target,
	text::text_scale,
};

const CODE_LINE: f32 = 20.;
const CODE_SIDE: f32 = 12.;
const CODE_TOP: f32 = 9.;
const CODE_BOTTOM: f32 = 10.;
const CELL_SIZE: f32 = 13.;
const CELL_LINE: f32 = 18.;
pub(super) const CELL_PAD: Point<f32> = Point { x: 8., y: 5. };
/// The room inside the tint of a name from the code.
const CODE_PAD: f32 = 4.;
const NARROWEST_COLUMN: f32 = 40.;

/// How the text around the view is written.
#[derive(Clone)]
pub(super) struct Look {
	pub font: Font,
	pub size: Pixels,
	pub line: Pixels,
	pub wrap: TextWrap,
	pub color: Hsla,
	pub scale: f32,
	/// Links are heavier than the words around.
	pub strong_links: bool,
	code: Font,
	code_size: Pixels,
	code_line: Pixels,
	cell_size: Pixels,
	cell_line: Pixels,
}

impl Look {
	pub fn of(style: &TextStyle, window: &Window) -> Self {
		let size = style.font_size.to_pixels(window.rem_size());
		let line = style.line_height.to_pixels(size.into(), window.rem_size());
		Self {
			font: style.font(),
			size,
			line: window.pixel_snap(line),
			wrap: style.text_wrap,
			color: style.color,
			scale: window.scale_factor(),
			strong_links: false,
			code: code_font(),
			code_size: code_size(),
			code_line: window.pixel_snap(px(CODE_LINE * code_scale())),
			cell_size: px(CELL_SIZE * text_scale(window)),
			cell_line: window.pixel_snap(px(CELL_LINE * text_scale(window))),
		}
	}

	/// Whether text measured with `other` measures the same with this.
	fn fits(&self, other: &Self) -> bool {
		self.font == other.font
			&& self.size == other.size
			&& self.line == other.line
			&& self.wrap == other.wrap
			&& self.scale == other.scale
			&& self.code == other.code
			&& self.code_size == other.code_size
			&& self.cell_size == other.cell_size
	}
}

/// What changes the colours but not where anything goes.
pub(super) struct Ink<'a> {
	pub theme: &'a Theme,
	/// The tokens of the code of this row, in bytes of the row.
	pub tokens: &'a [(Range<usize>, Token)],
	/// The link of the row that is lit.
	pub lit: Option<u16>,
	pub files: bool,
}

/// A stretch of a row's text laid out in its own box: the whole row, or a cell.
pub(super) struct Segment {
	/// Where its text starts in the row's.
	pub start: usize,
	pub len: usize,
	/// From the top left of the row.
	pub origin: Point<Pixels>,
	pub line_height: Pixels,
	pub lines: SmallVec<[WrappedLine; 1]>,
}

impl Segment {
	pub fn height(&self) -> Pixels {
		let lines: usize = self
			.lines
			.iter()
			.map(|line| line.wrap_boundaries().len() + 1)
			.sum();
		self.line_height * lines.max(1) as f32
	}

	/// The byte of the segment closest to a point of it, and whether the point is on the text.
	pub fn index(&self, at: Point<Pixels>) -> (usize, bool) {
		let mut top = px(0.);
		let mut start = 0;
		let last = self.lines.len().saturating_sub(1);
		for (number, line) in self.lines.iter().enumerate() {
			let height = self.line_height * (line.wrap_boundaries().len() + 1) as f32;
			if at.y < top + height || number == last {
				let y = (at.y - top).clamp(px(0.), height - px(0.5));
				let inside = at.y >= top && at.y < top + height;
				let place = point(at.x, y);
				let closest = line
					.closest_index_for_position(place, self.line_height)
					.unwrap_or_else(|index| index);
				let on = inside && line.index_for_position(place, self.line_height).is_ok();
				return (start + closest.min(line.len()), on);
			}
			top += height;
			start += line.len() + 1;
		}
		(0, false)
	}

	/// The boxes of the lines under a range of the segment's bytes, from its top left.
	pub fn boxes(&self, range: Range<usize>) -> SmallVec<[(Point<Pixels>, Pixels); 2]> {
		let mut boxes = SmallVec::new();
		let mut start = 0;
		let mut top = px(0.);
		for line in &self.lines {
			let layout = &line.unwrapped_layout;
			let breaks = line
				.wrap_boundaries()
				.iter()
				.map(|boundary| layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index);
			let mut from = 0;
			for to in breaks.chain([line.len()]) {
				let (first, last) = (start + from, start + to);
				// A selected line break shows as a little room after the text.
				let broken = to == line.len() && range.start <= last && range.end > last;
				if range.start < last && range.end > first || broken {
					let origin = layout.x_for_index(from);
					let x = |at: usize| layout.x_for_index(at.clamp(first, last) - start) - origin;
					let (a, b) = (x(range.start), x(range.end));
					let extra = if broken { px(4.) } else { px(0.) };
					// Text from right to left ends to the left of where it starts.
					boxes.push((point(a.min(b), top), (a.max(b) - a.min(b)) + extra));
				}
				from = to;
				top += self.line_height;
			}
			start += line.len() + 1;
		}
		boxes
	}
}

pub(super) struct Shaped {
	pub segments: SmallVec<[Segment; 1]>,
	pub height: Pixels,
}

/// The room over a row.
pub(super) fn gap(before: Option<&Row>, row: &Row) -> Pixels {
	let Some(before) = before else {
		return px(0.);
	};
	let table = matches!(before.kind, Kind::Cells { .. }) && matches!(row.kind, Kind::Cells { .. });
	let code = matches!(
		(&before.kind, &row.kind),
		(Kind::Code { code: a, .. }, Kind::Code { code: b, .. }) if a == b
	);
	px(match (&row.kind, &before.kind) {
		_ if code || table && row.join.text() == "\n" => 0.,
		_ if row.join.text().is_empty() => 0.,
		(Kind::Heading(_), Kind::Heading(_)) => 8.,
		(Kind::Heading(_), _) => 16.,
		(_, Kind::Heading(_)) => 6.,
		_ if row.depth > 0 && before.depth > 0 => 4.,
		_ => 10.,
	})
}

fn runs(row: &Row, range: Range<usize>, look: &Look, ink: &Ink, base: &TextRun) -> Vec<TextRun> {
	if matches!(row.kind, Kind::Code { .. }) {
		return code_runs(range, ink, base);
	}
	let em = f32::from(look.size);
	let mut out = Vec::with_capacity(row.runs.len() + 2);
	let mut at = 0;
	for (number, run) in row.runs.iter().enumerate() {
		let (start, end) = (at.max(range.start), (at + run.len).min(range.end));
		at += run.len;
		if start >= end {
			continue;
		}
		let style = run.style;
		let mut text = base.clone();
		text.len = end - start;
		if style.bold {
			text.font.weight = FontWeight(text.font.weight.0.max(600.));
		}
		if style.italic {
			text.font.style = FontStyle::Italic;
		}
		if style.strike {
			text.strikethrough = Some(StrikethroughStyle {
				thickness: px(1.),
				color: Some(ink.theme.text_3),
			});
		}
		if style.code {
			text.font = Font {
				fallbacks: base.font.fallbacks.clone(),
				..look.code.clone()
			};
			text.color = ink.theme.text_1;
		}
		if let Some(link) = style.link
			&& (ink.files || matches!(row.links[usize::from(link)], Target::Web(_)))
		{
			text.color = ink.theme.accent_ink;
			if look.strong_links {
				text.font.weight = FontWeight(text.font.weight.0.max(500.));
			}
			if ink.lit == Some(link) {
				text.underline = Some(UnderlineStyle {
					thickness: px(1.),
					..Default::default()
				});
			}
		}
		// The room of a tint goes in the spacing of the last letter before it and of its last
		// one, so the text still wraps as one.
		let next = row.runs.get(number + 1).is_some_and(|next| next.style.code);
		let last = row.text[start..end]
			.chars()
			.next_back()
			.map_or(0, char::len_utf8);
		if style.code != next && last > 0 {
			let mut edge = text.clone();
			edge.len = last;
			edge.letter_spacing += CODE_PAD / em;
			text.len -= last;
			out.extend([text, edge]);
		} else {
			out.push(text);
		}
	}
	out.retain(|run| run.len > 0);
	out
}

fn code_runs(range: Range<usize>, ink: &Ink, base: &TextRun) -> Vec<TextRun> {
	let run = |len, color| TextRun {
		len,
		color,
		..base.clone()
	};
	let plain = ink.theme.syntax.text;
	let mut out = Vec::with_capacity(ink.tokens.len() * 2 + 1);
	let mut at = range.start;
	for (token_range, token) in ink.tokens {
		let (start, end) = (token_range.start.max(at), token_range.end.min(range.end));
		if start >= end {
			continue;
		}
		if start > at {
			out.push(run(start - at, plain));
		}
		out.push(run(end - start, token.color(ink.theme)));
		at = end;
	}
	if at < range.end {
		out.push(run(range.end - at, plain));
	}
	out
}

fn shape(
	text: &str,
	runs: &[TextRun],
	size: Pixels,
	width: Option<Pixels>,
	wrap: TextWrap,
	window: &Window,
) -> SmallVec<[WrappedLine; 1]> {
	let text = SharedString::from(text.to_owned());
	window
		.text_system()
		.shape_text_with_wrap(text, size, runs, width, None, wrap)
		// Text that can't be shaped leaves its row empty.
		.unwrap_or_default()
}

fn base(row: &Row, look: &Look, ink: &Ink) -> TextRun {
	let mut run = TextRun {
		len: 0,
		font: look.font.clone(),
		color: look.color,
		..Default::default()
	};
	match &row.kind {
		Kind::Code { .. } => run.font = look.code.clone(),
		Kind::Heading(_) => run.font.weight = FontWeight(600.),
		Kind::Cells { head: true, .. } => {
			run.font.weight = FontWeight(600.);
			run.color = ink.theme.text_2;
		}
		_ if !row.quotes.is_empty() => run.color = ink.theme.text_2,
		_ => {}
	}
	run
}

/// Lays a row out in `width` pixels. `columns` are those of its table.
pub(super) fn shape_row(
	row: &Row,
	width: Pixels,
	columns: &[Pixels],
	look: &Look,
	ink: &Ink,
	window: &Window,
) -> Shaped {
	let x = px(f32::from(row.x));
	let room = (width - x).max(px(NARROWEST_COLUMN));
	let base = base(row, look, ink);
	let whole = 0..row.text.len();
	let mut segments = SmallVec::new();
	let height = match &row.kind {
		Kind::Rule => px(1.),
		Kind::Code { first, last, .. } => {
			let top = if *first { CODE_TOP } else { 0. };
			let bottom = if *last { CODE_BOTTOM } else { 0. };
			let runs = runs(row, whole, look, ink, &base);
			let inner = (room - px(CODE_SIDE * 2.)).max(px(NARROWEST_COLUMN));
			let segment = Segment {
				start: 0,
				len: row.text.len(),
				origin: point(x + px(CODE_SIDE), px(top)),
				line_height: look.code_line,
				lines: shape(
					&row.text,
					&runs,
					look.code_size,
					Some(inner),
					TextWrap::Greedy,
					window,
				),
			};
			let height = segment.height() + px(top + bottom);
			segments.push(segment);
			height
		}
		Kind::Cells { cells, aligns, .. } => {
			let mut left = x;
			let mut tallest = look.cell_line;
			for (number, column) in columns.iter().enumerate() {
				let cell = cells.get(number).cloned().unwrap_or(0..0);
				let runs = runs(row, cell.clone(), look, ink, &base);
				let inner = (*column - px(CELL_PAD.x * 2.)).max(px(8.));
				let lines = shape(
					&row.text[cell.clone()],
					&runs,
					look.cell_size,
					Some(inner),
					TextWrap::Greedy,
					window,
				);
				// A cell of one line sits where its column says.
				let spare = match lines.first() {
					Some(line) if lines.len() == 1 && line.wrap_boundaries().is_empty() => {
						(inner - line.unwrapped_layout.width).max(px(0.))
					}
					_ => px(0.),
				};
				let shift = match aligns.get(number) {
					Some(Alignment::Center) => spare / 2.,
					Some(Alignment::Right) => spare,
					_ => px(0.),
				};
				let segment = Segment {
					start: cell.start,
					len: cell.len(),
					origin: point(left + px(CELL_PAD.x) + shift, px(CELL_PAD.y)),
					line_height: look.cell_line,
					lines,
				};
				tallest = tallest.max(segment.height());
				segments.push(segment);
				left += *column;
			}
			tallest + px(CELL_PAD.y * 2. + 1.)
		}
		kind => {
			let (size, line) = match kind {
				Kind::Heading(1 | 2) => (look.size + px(1.), look.line),
				_ => (look.size, look.line),
			};
			let runs = runs(row, whole, look, ink, &base);
			let segment = Segment {
				start: 0,
				len: row.text.len(),
				origin: point(x, px(0.)),
				line_height: line,
				lines: shape(&row.text, &runs, size, Some(room), look.wrap, window),
			};
			let height = segment.height();
			segments.push(segment);
			height
		}
	};
	Shaped { segments, height }
}

/// How wide each cell of a row would be on a single line, with its room.
fn natural(row: &Row, look: &Look, ink: &Ink, window: &Window) -> Arc<[Pixels]> {
	let Kind::Cells { cells, .. } = &row.kind else {
		return Arc::default();
	};
	let base = base(row, look, ink);
	cells
		.iter()
		.map(|cell| {
			let runs = runs(row, cell.clone(), look, ink, &base);
			let lines = shape(
				&row.text[cell.clone()],
				&runs,
				look.cell_size,
				None,
				TextWrap::Greedy,
				window,
			);
			let widest = lines
				.iter()
				.map(|line| line.unwrapped_layout.width)
				.fold(px(0.), Pixels::max);
			widest.ceil() + px(CELL_PAD.x * 2. + 1.)
		})
		.collect()
}

/// Shares `room` between columns that want `wanted`: the narrow ones get theirs, and what is
/// left is split among the wide ones.
fn fit(wanted: &[Pixels], room: Pixels) -> Vec<Pixels> {
	let floor = px(NARROWEST_COLUMN);
	let mut widths: Vec<Pixels> = wanted.iter().map(|width| (*width).max(floor)).collect();
	let total = widths.iter().fold(px(0.), |sum, width| sum + *width);
	if total <= room {
		return widths;
	}
	let mut order: Vec<usize> = (0..widths.len()).collect();
	order.sort_by(|a, b| {
		widths[*a]
			.partial_cmp(&widths[*b])
			.expect("widths are numbers")
	});
	let mut left = room;
	for (done, column) in order.iter().enumerate() {
		let share = left / (order.len() - done) as f32;
		widths[*column] = widths[*column].min(share.max(floor));
		left = (left - widths[*column]).max(px(0.));
	}
	widths
}

/// Where each row of a document is at one width.
pub(super) struct Arrangement {
	pub width: Pixels,
	look: Look,
	/// The height of each row, once measured.
	heights: Vec<Option<Pixels>>,
	natural: Vec<Option<Arc<[Pixels]>>>,
	/// The columns of the table each row of one belongs to.
	columns: HashMap<usize, Arc<[Pixels]>>,
	/// The top of each row, and the room over it.
	pub tops: Vec<(Pixels, Pixels)>,
	pub height: Pixels,
	stale: bool,
	/// How many rows have been shaped to measure them.
	pub measured: usize,
}

impl Arrangement {
	pub fn new(width: Pixels, look: Look) -> Self {
		Self {
			width,
			look,
			heights: Vec::new(),
			natural: Vec::new(),
			columns: HashMap::new(),
			tops: Vec::new(),
			height: px(0.),
			stale: true,
			measured: 0,
		}
	}

	pub fn is_for(&self, width: Pixels, look: &Look) -> bool {
		self.width == width && self.look.fits(look)
	}

	/// The colour does not move anything, so an arrangement serves for every one.
	pub fn recolor(&mut self, look: &Look) {
		self.look.color = look.color;
	}

	pub fn look(&self) -> &Look {
		&self.look
	}

	/// The rows from `first` on are others.
	pub fn changed(&mut self, first: usize) {
		self.heights.truncate(first);
		self.natural.truncate(first);
		self.stale = true;
	}

	pub fn columns(&self, row: usize) -> &[Pixels] {
		self.columns.get(&row).map_or(&[], |columns| columns)
	}

	/// Measures what is new and places every row.
	pub fn arrange(&mut self, rows: &[Arc<Row>], theme: &Theme, window: &Window) {
		if !self.stale {
			return;
		}
		self.stale = false;
		self.heights.resize(rows.len(), None);
		self.natural.resize(rows.len(), None);
		let ink = Ink {
			theme,
			tokens: &[],
			lit: None,
			files: false,
		};
		self.tables(rows, &ink, window);
		let mut top = px(0.);
		self.tops.clear();
		for (index, row) in rows.iter().enumerate() {
			let height = match self.heights[index] {
				Some(height) => height,
				None => {
					let columns = self.columns.get(&index).map_or(&[][..], |columns| columns);
					let shaped = shape_row(row, self.width, columns, &self.look, &ink, window);
					self.measured += 1;
					self.heights[index] = Some(shaped.height);
					shaped.height
				}
			};
			let gap = gap(index.checked_sub(1).map(|before| &*rows[before]), row);
			self.tops.push((top + gap, gap));
			top += gap + height;
		}
		self.height = top;
	}

	/// Settles the columns of every table. A row whose columns moved is measured again.
	fn tables(&mut self, rows: &[Arc<Row>], ink: &Ink, window: &Window) {
		let mut index = 0;
		let mut columns = HashMap::new();
		while index < rows.len() {
			let Kind::Cells { aligns, .. } = &rows[index].kind else {
				index += 1;
				continue;
			};
			let mut wanted = vec![px(0.); aligns.len()];
			let mut end = index;
			while let Some(row) = rows.get(end)
				&& matches!(row.kind, Kind::Cells { head, .. } if end == index || !head)
			{
				let natural =
					self.natural[end].get_or_insert_with(|| natural(row, &self.look, ink, window));
				for (wanted, width) in wanted.iter_mut().zip(natural.iter()) {
					*wanted = (*wanted).max(*width);
				}
				end += 1;
			}
			let room = self.width - px(f32::from(rows[index].x));
			let widths: Arc<[Pixels]> = fit(&wanted, room).into();
			for row in index..end {
				if self.columns.get(&row) != Some(&widths)
					&& let Some(height) = self.heights.get_mut(row)
				{
					*height = None;
				}
				columns.insert(row, widths.clone());
			}
			index = end;
		}
		self.columns = columns;
	}

	/// The first row that ends below `y`.
	pub fn row_at(&self, y: Pixels) -> usize {
		self.tops
			.partition_point(|(top, _)| *top <= y)
			.saturating_sub(1)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn columns_share_the_room() {
		assert_eq!(fit(&[px(50.), px(60.)], px(300.)), [px(50.), px(60.)]);
		assert_eq!(
			fit(&[px(500.), px(50.), px(900.)], px(350.)),
			[px(150.), px(50.), px(150.)]
		);
		// Too many to fit keep a width that can be read, past the edge.
		assert_eq!(fit(&[px(90.); 4], px(60.)), [px(40.); 4]);
	}
}
