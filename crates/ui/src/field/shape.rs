//! From text to glyphs: where each character of a row is.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui::{
	Font, FontWeight, LineLayout, Pixels, ShapedGlyph, ShapedRun, TextRun, WindowTextSystem,
	baseline_in_line, point, px,
};
use icu_segmenter::LineSegmenter;
use smallvec::SmallVec;
use unicode_bidi::{BidiClass, BidiInfo, Level, bidi_class};
use unicode_segmentation::UnicodeSegmentation;

use super::content::MENTION;

#[derive(Clone)]
pub(super) struct Shaper {
	pub text_system: Rc<WindowTextSystem>,
	pub font: Font,
	pub size: Pixels,
	/// How many times bigger than drawn the text of the window is.
	pub text_scale: f32,
	/// How many pixels of the screen are in one of the window.
	pub scale: f32,
}

impl PartialEq for Shaper {
	fn eq(&self, other: &Self) -> bool {
		self.font == other.font
			&& self.size == other.size
			&& self.text_scale == other.text_scale
			&& self.scale == other.scale
			&& Rc::ptr_eq(&self.text_system, &other.text_system)
	}
}

/// A stretch of text, ready to paint, and the room each character takes in it.
#[derive(Debug)]
pub(super) struct Shaped {
	pub line: Arc<LineLayout>,
	clusters: Vec<Cluster>,
}

/// The glyphs of one or more characters that can't be told apart, by their offset.
#[derive(Clone, Copy, Debug)]
struct Cluster {
	at: usize,
	left: Pixels,
	right: Pixels,
}

/// What a person sees as one character. `left` and `right` are where it is, whatever the
/// direction it is read in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cell {
	pub start: usize,
	pub end: usize,
	pub left: Pixels,
	pub right: Pixels,
	pub is_rtl: bool,
}

/// The directions of a line that has text read from right to left.
#[derive(Debug)]
pub(super) struct Bidi {
	/// Whether the line as a whole is read from right to left.
	pub is_rtl: bool,
	levels: Vec<Level>,
}

impl Bidi {
	pub fn of(text: &str) -> Option<Self> {
		let has_rtl = text.chars().any(|c| {
			!c.is_ascii()
				&& matches!(
					bidi_class(c),
					BidiClass::R
						| BidiClass::AL
						| BidiClass::AN
						| BidiClass::RLE
						| BidiClass::RLO
						| BidiClass::RLI
				)
		});
		if !has_rtl {
			return None;
		}
		let info = BidiInfo::new(text, None);
		Some(Self {
			is_rtl: info
				.paragraphs
				.first()
				.is_some_and(|paragraph| paragraph.level.is_rtl()),
			levels: info.levels,
		})
	}

	fn is_rtl_at(&self, at: usize) -> bool {
		self.levels.get(at).is_some_and(Level::is_rtl)
	}
}

/// What a row is made of besides its letters. Offsets are counted from the start of the row.
#[derive(Clone, Copy, Default)]
pub(super) struct Inline<'a> {
	/// Where the mentions are and how wide each one is.
	pub mentions: &'a [(usize, Pixels)],
	/// The name being written, a little heavier.
	pub call: Option<&'a Range<usize>>,
	/// Whether the line the row is part of is read from right to left, if it has such text.
	pub base_is_rtl: Option<bool>,
}

impl Shaper {
	fn runs(&self, range: Range<usize>, call: Option<&Range<usize>>) -> SmallVec<[TextRun; 3]> {
		let call = call.map_or(0..0, |call| {
			call.start.clamp(range.start, range.end)..call.end.clamp(range.start, range.end)
		});
		let run = |len: usize, weight: Option<FontWeight>| TextRun {
			len,
			font: Font {
				weight: weight.unwrap_or(self.font.weight),
				..self.font.clone()
			},
			..TextRun::default()
		};
		if call.is_empty() {
			return SmallVec::from_iter([run(range.len(), None)]);
		}
		[
			run(call.start - range.start, None),
			run(call.len(), Some(FontWeight::MEDIUM)),
			run(range.end - call.end, None),
		]
		.into_iter()
		.filter(|run| run.len > 0)
		.collect()
	}

	/// How far the baseline is from the top of a row, and the height of a letter such as x.
	pub fn baseline(&self, row_height: Pixels) -> (Pixels, Pixels) {
		let font = self.text_system.resolve_font(&self.font);
		let ascent = self.text_system.ascent(font, self.size);
		// Fonts count it down from the baseline, as a negative number.
		let descent = self.text_system.descent(font, self.size).abs();
		let baseline = baseline_in_line(row_height, ascent, descent, self.scale);
		(baseline, self.text_system.x_height(font, self.size))
	}

	pub fn width_of(&self, text: &str, size: Pixels, weight: FontWeight) -> Pixels {
		let run = TextRun {
			len: text.len(),
			font: Font {
				weight,
				..self.font.clone()
			},
			..TextRun::default()
		};
		self.text_system.layout_line(text, size, &[run], None).width
	}

	pub fn shape(&self, text: &str, inline: Inline) -> Shaped {
		if inline.mentions.is_empty() && inline.base_is_rtl.is_none() {
			let runs = self.runs(0..text.len(), inline.call);
			let line = self.text_system.layout_line(text, self.size, &runs, None);
			let mut clusters = Vec::new();
			gather(&line, 0, 0, px(0.), &mut clusters);
			return Shaped::new(line, clusters);
		}

		enum Part {
			Text(usize, Arc<LineLayout>),
			Mention(usize, Pixels),
		}
		// Each part is shaped alone, so an invisible mark tells it which way the whole line goes.
		let mark = match inline.base_is_rtl {
			Some(true) => "\u{200F}",
			Some(false) => "\u{200E}",
			None => "",
		};
		let shape_part = |range: Range<usize>| {
			let mut runs = self.runs(range.clone(), inline.call);
			runs[0].len += mark.len();
			let part = format!("{mark}{}", &text[range]);
			self.text_system.layout_line(part, self.size, &runs, None)
		};
		let mut parts = SmallVec::<[Part; 4]>::new();
		let mut start = 0;
		for (at, width) in inline.mentions {
			if start < *at {
				parts.push(Part::Text(start, shape_part(start..*at)));
			}
			parts.push(Part::Mention(*at, *width));
			start = at + MENTION.len_utf8();
		}
		if start < text.len() {
			parts.push(Part::Text(start, shape_part(start..text.len())));
		}
		if inline.base_is_rtl == Some(true) {
			parts.reverse();
		}

		let mut line = LineLayout {
			font_size: self.size,
			len: text.len(),
			..LineLayout::default()
		};
		let mut clusters = Vec::new();
		let mut x = px(0.);
		for part in parts {
			match part {
				Part::Text(at, part) => {
					gather(&part, mark.len(), at, x, &mut clusters);
					line.runs.extend(part.runs.iter().map(|run| {
						ShapedRun {
							font_id: run.font_id,
							glyphs: run
								.glyphs
								.iter()
								.filter(|glyph| glyph.index >= mark.len())
								.map(|glyph| ShapedGlyph {
									index: glyph.index - mark.len() + at,
									position: point(glyph.position.x + x, glyph.position.y),
									..glyph.clone()
								})
								.collect(),
						}
					}));
					line.ascent = line.ascent.max(part.ascent);
					line.descent = line.descent.max(part.descent);
					x += part.width;
				}
				Part::Mention(at, width) => {
					clusters.push(Cluster {
						at,
						left: x,
						right: x + width,
					});
					x += width;
				}
			}
		}
		line.width = x;
		Shaped::new(Arc::new(line), clusters)
	}
}

/// The room of each glyph, which goes up to where the next one is painted. Leaves out the glyphs
/// before `from`, and what is there is at `at` in the row.
fn gather(line: &LineLayout, from: usize, at: usize, x: Pixels, clusters: &mut Vec<Cluster>) {
	let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs).peekable();
	while let Some(glyph) = glyphs.next() {
		let next = glyphs.peek().map_or(line.width, |next| next.position.x);
		if glyph.index >= from {
			clusters.push(Cluster {
				at: glyph.index - from + at,
				left: x + glyph.position.x,
				right: x + next.max(glyph.position.x),
			});
		}
	}
}

impl Shaped {
	fn new(line: Arc<LineLayout>, mut clusters: Vec<Cluster>) -> Self {
		clusters.sort_by_key(|cluster| cluster.at);
		clusters.dedup_by(|next, cluster| {
			let is_same = next.at == cluster.at;
			if is_same {
				cluster.left = cluster.left.min(next.left);
				cluster.right = cluster.right.max(next.right);
			}
			is_same
		});
		Self { line, clusters }
	}

	/// The characters in the order they are written. `bidi` is of the whole line, and the row
	/// starts at `offset` in it.
	pub fn cells(&self, text: &str, bidi: Option<&Bidi>, offset: usize) -> Vec<Cell> {
		let mut cells = Vec::<Cell>::new();
		let mut clusters = self.clusters.iter().peekable();
		// Letters joined in one glyph, such as "ffi", share its room.
		let mut shared_from = 0;
		for (start, character) in text.grapheme_indices(true) {
			let end = start + character.len();
			let mut room: Option<(Pixels, Pixels)> = None;
			while let Some(cluster) = clusters.next_if(|cluster| cluster.at < end) {
				room = Some(match room {
					Some((left, right)) => (left.min(cluster.left), right.max(cluster.right)),
					None => (cluster.left, cluster.right),
				});
			}
			if room.is_some() {
				share(&mut cells[shared_from..]);
				shared_from = cells.len();
			}
			let (left, right) = room.unwrap_or_default();
			cells.push(Cell {
				start,
				end,
				left,
				right,
				is_rtl: bidi.is_some_and(|bidi| bidi.is_rtl_at(offset + start)),
			});
		}
		share(&mut cells[shared_from..]);
		cells
	}

	/// Where each row starts, with the line breaks of the rest of the app's text: as much as fits,
	/// with the spaces at the end hanging.
	pub fn row_starts(&self, text: &str, width: Pixels) -> Vec<usize> {
		let mut starts = vec![0];
		if self.line.width <= width {
			return starts;
		}
		let segmenter = LineSegmenter::new_for_non_complex_scripts(Default::default());
		let mut breaks = segmenter.segment_str(text).peekable();
		let mut row = px(0.);
		let mut row_start = 0;
		// Where the row could end, and how wide what would go down with it is.
		let mut candidate: Option<(usize, Pixels)> = None;
		for cluster in &self.clusters {
			while breaks.next_if(|at| *at < cluster.at).is_some() {}
			if breaks.next_if_eq(&cluster.at).is_some() && cluster.at > row_start {
				candidate = Some((cluster.at, px(0.)));
			}
			let room = cluster.right - cluster.left;
			let is_space = text.as_bytes()[cluster.at] == b' ';
			if !is_space && row + room > width && cluster.at > row_start {
				let fitting = match candidate.take() {
					Some(candidate) => Some(candidate),
					None => is_boundary(text, cluster.at).then_some((cluster.at, px(0.))),
				};
				if let Some((at, rest)) = fitting {
					starts.push(at);
					row_start = at;
					row = rest;
				}
			}
			row += room;
			if let Some((_, rest)) = &mut candidate {
				*rest += room;
			}
		}
		starts
	}
}

fn share(cells: &mut [Cell]) {
	let count = cells.len();
	let Some(&Cell { left, right, .. }) = cells.first() else {
		return;
	};
	if count == 1 {
		return;
	}
	let step = (right - left) / count as f32;
	for (ix, cell) in cells.iter_mut().enumerate() {
		let from_left = if cell.is_rtl { count - 1 - ix } else { ix };
		cell.left = left + step * from_left as f32;
		cell.right = cell.left + step;
	}
}

fn is_boundary(text: &str, at: usize) -> bool {
	unicode_segmentation::GraphemeCursor::new(at, text.len(), true)
		.is_boundary(text, 0)
		.unwrap_or(true)
}
