//! What a screen reader is told: the text row by row, and where each character is.

use gpui::{
	A11ySubtreeBuilder, Bounds, Context, Pixels, Point, Window,
	accesskit::{ActionData, Node, NodeId, Rect, Role, TextDirection, TextPosition, TextSelection},
	point, px, size,
};
use unicode_segmentation::UnicodeSegmentation;

use super::{
	Field,
	content::{Content, MENTION},
	layout::{Layout, RowIx},
	model::{EditKind, Selection},
};

/// A run can't number more characters than these.
const MOST_IN_A_RUN: usize = 255;

/// A stretch of a row.
#[derive(Default)]
struct Run {
	/// The offset of each character in the text, and of the end.
	offsets: Vec<usize>,
	value: String,
	lengths: Vec<u8>,
	words: Vec<u8>,
	/// Where it is, if it is seen.
	place: Option<Place>,
	is_rtl: bool,
	/// Whether it goes on from the run before, in the same row.
	continues: bool,
}

/// Where a run is in the window, and its characters from where it starts to be read. All of it in
/// the pixels of the screen.
struct Place {
	bounds: Rect,
	positions: Vec<f32>,
	widths: Vec<f32>,
}

#[derive(Default)]
pub(super) struct Spoken {
	runs: Vec<Run>,
	/// The ids the runs were given, to understand what the screen reader asks for.
	ids: Vec<NodeId>,
	selection: Selection,
	is_at_row_end: bool,
	is_disabled: bool,
	is_read_only: bool,
}

impl Spoken {
	/// The run and the character of an offset. Where a row wraps, it is the start of the next one
	/// unless the caret is at the end of the row.
	fn position(&self, at: usize, at_row_end: bool) -> Option<TextPosition> {
		let mut ix = self
			.runs
			.partition_point(|run| run.offsets[0] <= at)
			.checked_sub(1)?;
		if at_row_end && ix > 0 && self.runs[ix].offsets[0] == at {
			ix -= 1;
		}
		let character_index = self.runs[ix].offsets.partition_point(|offset| *offset < at);
		Some(TextPosition {
			node: *self.ids.get(ix)?,
			character_index: character_index.min(self.runs[ix].lengths.len()),
		})
	}

	fn offset(&self, position: &TextPosition) -> Option<usize> {
		let ix = self.ids.iter().position(|id| *id == position.node)?;
		self.runs[ix].offsets.get(position.character_index).copied()
	}

	#[cfg(test)]
	pub fn runs_read(&self) -> impl Iterator<Item = &str> {
		self.runs.iter().map(|run| run.value.as_str())
	}

	pub fn write(&mut self, builder: &mut A11ySubtreeBuilder) {
		self.ids = (0..self.runs.len())
			.map(|ix| builder.synthetic_node_id(ix))
			.collect();
		for (ix, run) in self.runs.iter().enumerate() {
			let mut node = Node::new(Role::TextRun);
			node.set_value(run.value.as_str());
			node.set_character_lengths(run.lengths.as_slice());
			node.set_word_starts(run.words.as_slice());
			node.set_text_direction(if run.is_rtl {
				TextDirection::RightToLeft
			} else {
				TextDirection::LeftToRight
			});
			if let Some(place) = &run.place {
				node.set_bounds(place.bounds);
				node.set_character_positions(place.positions.as_slice());
				node.set_character_widths(place.widths.as_slice());
			}
			if run.continues {
				node.set_previous_on_line(self.ids[ix - 1]);
			}
			if self.runs.get(ix + 1).is_some_and(|next| next.continues) {
				node.set_next_on_line(self.ids[ix + 1]);
			}
			builder.push_child(self.ids[ix], node);
		}
		let Selection { anchor, head } = self.selection;
		let selection = self
			.position(anchor, self.is_at_row_end && anchor == head)
			.zip(self.position(head, self.is_at_row_end));
		let field = builder.parent_node();
		if let Some((anchor, focus)) = selection {
			field.set_text_selection(TextSelection { anchor, focus });
		}
		if self.is_disabled {
			field.set_disabled();
		}
		if self.is_read_only {
			field.set_read_only();
		}
	}
}

/// What takes one place in a row, ready to be put in a run.
struct Character {
	at: usize,
	end: usize,
	text: String,
	starts_word: bool,
	left: Pixels,
	width: Pixels,
}

impl Field {
	pub(super) fn tell_what_is_seen(&self, seen: &[(RowIx, Pixels)], scale: f32) {
		let Some(layout) = &self.layout else {
			return;
		};
		let mut runs = Vec::new();
		for (range, row) in layout.all_rows() {
			let y = row.and_then(|row| seen.iter().find(|(ix, _)| *ix == row));
			let characters = self.characters(layout, range.clone(), y.map(|(row, _)| *row));
			let is_rtl = layout.is_rtl(range.start);
			for (ix, characters) in chunks(&characters).enumerate() {
				let top = y.map(|(_, y)| self.bounds.origin + point(px(0.), *y));
				let height = layout.form().row_height;
				let place = top.map(|top| place(characters, top, height, scale, is_rtl));
				runs.push(Run {
					place,
					is_rtl,
					continues: ix > 0,
					..Run::new(characters, range.end)
				});
			}
		}
		// The break is the last character of its line.
		for ix in 1..runs.len() {
			let start = runs[ix].offsets[0];
			let before = &mut runs[ix - 1];
			if before.offsets.last().is_some_and(|end| end + 1 == start) {
				before.end_line(start);
			}
		}
		let mut spoken = self.spoken.borrow_mut();
		spoken.runs = runs;
		spoken.selection = self.model.selection();
		spoken.is_at_row_end = self.is_at_row_end;
		spoken.is_disabled = self.options.is_disabled;
		spoken.is_read_only = self.options.is_read_only;
	}

	fn characters(
		&self,
		layout: &Layout,
		range: std::ops::Range<usize>,
		row: Option<RowIx>,
	) -> Vec<Character> {
		let text = &self.model.text()[range.clone()];
		let cells = row.map(|row| (layout.lead(row), layout.characters(row)));
		let mut words = text
			.split_word_bound_indices()
			.filter(|(_, word)| !word.starts_with(char::is_whitespace))
			.map(|(at, _)| at)
			.peekable();
		text.grapheme_indices(true)
			.enumerate()
			.map(|(ix, (at, character))| {
				let mut starts_word = false;
				while words.next_if(|word| *word < at + character.len()).is_some() {
					starts_word = true;
				}
				let text = if character.starts_with(MENTION) {
					let end = range.start + at + character.len();
					self.model.content().plain_in(range.start + at..end)
				} else {
					character.to_owned()
				};
				let cell = cells.and_then(|(lead, cells)| Some((lead, cells.get(ix)?)));
				Character {
					at: range.start + at,
					end: range.start + at + character.len(),
					text: shorten(text),
					starts_word,
					left: cell.map_or(px(0.), |(lead, cell)| lead + cell.left),
					width: cell.map_or(px(0.), |(_, cell)| cell.right - cell.left),
				}
			})
			.collect()
	}

	pub(super) fn on_spoken_selection(
		&mut self,
		data: &ActionData,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let ActionData::SetTextSelection(selection) = data else {
			return;
		};
		let asked = {
			let spoken = self.spoken.borrow();
			spoken
				.offset(&selection.anchor)
				.zip(spoken.offset(&selection.focus))
		};
		let end = self.model.text().len();
		if let Some((anchor, head)) = asked.filter(|(anchor, head)| *anchor.max(head) <= end) {
			self.select(Selection { anchor, head }, window, cx);
		}
	}

	pub(super) fn on_spoken_text(
		&mut self,
		data: &ActionData,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if let (ActionData::Value(text), true) = (data, self.can_edit()) {
			self.insert(Content::from_text(text), EditKind::Whole, window, cx);
		}
	}

	pub(super) fn on_spoken_value(
		&mut self,
		data: &ActionData,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if let (ActionData::Value(text), true) = (data, self.can_edit()) {
			self.model.select(Selection::of(0..self.model.text().len()));
			self.insert(Content::from_text(text), EditKind::Whole, window, cx);
		}
	}
}

/// The stretches of a row that fit in a run. A row with nothing still has one.
fn chunks(characters: &[Character]) -> impl Iterator<Item = &[Character]> {
	// The break of the line has to fit too.
	let most = MOST_IN_A_RUN - 1;
	let count = characters.len().div_ceil(most).max(1);
	(0..count).map(move |ix| &characters[ix * most..characters.len().min((ix + 1) * most)])
}

/// Only what its length can be told of.
fn shorten(mut text: String) -> String {
	let end = text.floor_char_boundary(u8::MAX as usize);
	text.truncate(end);
	text
}

/// Where some characters are, from the start of the text they are in.
fn place(
	characters: &[Character],
	top: Point<Pixels>,
	height: Pixels,
	scale: f32,
	is_rtl: bool,
) -> Place {
	let left = characters.iter().map(|one| one.left).reduce(Pixels::min);
	let left = left.unwrap_or_default();
	let right = characters.iter().map(|one| one.left + one.width);
	let width = right.reduce(Pixels::max).unwrap_or_default() - left;
	let bounds = Bounds {
		origin: top + point(left, px(0.)),
		size: size(width, height),
	};
	let scaled = |at: Pixels| f64::from(f32::from(at) * scale);
	let position = |one: &Character| {
		let from_left = one.left - left;
		let from_start = if is_rtl {
			width - from_left - one.width
		} else {
			from_left
		};
		f32::from(from_start) * scale
	};
	Place {
		bounds: Rect {
			x0: scaled(bounds.left()),
			y0: scaled(bounds.top()),
			x1: scaled(bounds.right()),
			y1: scaled(bounds.bottom()),
		},
		positions: characters.iter().map(position).collect(),
		widths: characters
			.iter()
			.map(|one| f32::from(one.width) * scale)
			.collect(),
	}
}

impl Run {
	fn new(characters: &[Character], row_end: usize) -> Self {
		let end = characters.last().map_or(row_end, |last| last.end);
		Self {
			offsets: characters.iter().map(|one| one.at).chain([end]).collect(),
			value: characters.iter().map(|one| one.text.as_str()).collect(),
			lengths: characters.iter().map(|one| one.text.len() as u8).collect(),
			words: (0u8..)
				.zip(characters)
				.filter(|(_, one)| one.starts_word)
				.map(|(ix, _)| ix)
				.collect(),
			..Self::default()
		}
	}

	/// Adds the break that leaves the next line at `next`.
	fn end_line(&mut self, next: usize) {
		self.offsets.push(next);
		self.value.push('\n');
		self.lengths.push(1);
		if let Some(place) = &mut self.place {
			let end = place.positions.last().zip(place.widths.last());
			place
				.positions
				.push(end.map_or(0., |(position, width)| position + width));
			place.widths.push(0.);
		}
	}
}
