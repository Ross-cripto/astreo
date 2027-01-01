use std::{ops::Range, sync::Arc};

use gpui::{
	App, Div, Hsla, IntoElement, Pixels, RenderOnce, ShapedLine, SharedString, StyledText,
	TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::{
	ActiveTheme, TextExt, Theme,
	code_look::{code_font, code_scale, code_size},
};

/// What a piece of code is, which gives it its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
	Attribute,
	Punctuation,
	Comment,
	Keyword,
	Function,
	Type,
	String,
	Number,
}

impl Token {
	pub(crate) fn color(self, theme: &Theme) -> Hsla {
		let syntax = &theme.syntax;
		match self {
			Self::Attribute => syntax.attribute,
			Self::Punctuation => syntax.punctuation,
			Self::Comment => syntax.comment,
			Self::Keyword => syntax.keyword,
			Self::Function => syntax.function,
			Self::Type => syntax.type_,
			Self::String => syntax.string,
			Self::Number => syntax.number,
		}
	}
}

/// The runs of a line of code. The tokens are in order and don't overlap.
pub(crate) fn runs(text: &str, tokens: &[(Range<usize>, Token)], theme: &Theme) -> Vec<TextRun> {
	let font = code_font();
	let run = |len, color| TextRun {
		len,
		font: font.clone(),
		color,
		..Default::default()
	};
	let mut runs = Vec::with_capacity(tokens.len() * 2 + 1);
	let mut at = 0;
	for (range, token) in tokens {
		if range.start > at {
			runs.push(run(range.start - at, theme.syntax.text));
		}
		runs.push(run(range.len(), token.color(theme)));
		at = range.end;
	}
	if at < text.len() {
		runs.push(run(text.len() - at, theme.syntax.text));
	}
	runs
}

/// Code inside another element, which gives it its size.
pub fn code_text(
	text: impl Into<SharedString>,
	tokens: &[(Range<usize>, Token)],
	cx: &App,
) -> StyledText {
	let text = text.into();
	let runs = runs(&text, tokens, cx.theme());
	StyledText::new(text).with_runs(runs)
}

/// A name from the code inside a sentence.
pub fn inline_code(text: impl Into<SharedString>, size: f32, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.mono()
		.text_px(size)
		.px(px(5.))
		.py(px(1.))
		.rounded(px(5.))
		.bg(theme.fill_2)
		.text_color(theme.text_1)
		.whitespace_nowrap()
		.child(text.into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineChange {
	#[default]
	Same,
	Added,
	Removed,
}

/// A line of code with its number and what happened to it.
#[derive(IntoElement)]
pub struct CodeLine {
	number: u32,
	text: SharedString,
	tokens: Arc<[(Range<usize>, Token)]>,
	words: Arc<[Range<usize>]>,
	found: Arc<[(Range<usize>, bool)]>,
	change: LineChange,
	lit: bool,
	fails: bool,
	height: f32,
	slid: Pixels,
}

/// The columns a tab goes up to.
const TAB: usize = 4;

/// The letters that fit before this place of a line, with its tabs as wide as they are drawn.
pub fn code_columns(text: &str) -> usize {
	text.chars().fold(0, |column, c| match c {
		'\t' => column + TAB - column % TAB,
		_ => column + 1,
	})
}

/// How wide a letter of a line of code is.
pub fn code_letter(window: &Window, cx: &App) -> Pixels {
	let runs = runs(" ", &[], cx.theme());
	let text = window.text_system();
	text.shape_line(" ".into(), code_size(), &runs, None).width
}

/// How high a line of code drawn with this height is, in the size the person chose.
pub fn code_height(drawn: f32) -> Pixels {
	px(drawn * code_scale()).round()
}

/// A line with spaces for its tabs, and where each of its bytes is now.
fn without_tabs(text: &str) -> (String, Vec<usize>) {
	let (mut drawn, mut places) = (String::new(), Vec::new());
	let mut column = 0;
	for c in text.chars() {
		places.resize(places.len() + c.len_utf8(), drawn.len());
		if c == '\t' {
			let spaces = TAB - column % TAB;
			drawn.extend(std::iter::repeat_n(' ', spaces));
			column += spaces;
		} else {
			drawn.push(c);
			column += 1;
		}
	}
	places.push(drawn.len());
	(drawn, places)
}

pub fn code_line(
	number: u32,
	text: impl Into<SharedString>,
	tokens: impl Into<Arc<[(Range<usize>, Token)]>>,
) -> CodeLine {
	CodeLine {
		number,
		text: text.into(),
		tokens: tokens.into(),
		words: Arc::default(),
		found: Arc::default(),
		change: LineChange::default(),
		lit: false,
		fails: false,
		height: 21.,
		slid: px(0.),
	}
}

impl CodeLine {
	/// What happened to the line, and which of its words are the change.
	pub fn change(mut self, change: LineChange, words: impl Into<Arc<[Range<usize>]>>) -> Self {
		(self.change, self.words) = (change, words.into());
		self
	}

	/// What is being searched for in the line, and whether each is the one the person is at.
	pub fn found(mut self, found: impl Into<Arc<[(Range<usize>, bool)]>>) -> Self {
		self.found = found.into();
		self
	}

	/// A note talks about this line.
	pub fn lit(mut self, lit: bool) -> Self {
		self.lit = lit;
		self
	}

	/// Something goes wrong in this line.
	pub fn fails(mut self, fails: bool) -> Self {
		self.fails = fails;
		self
	}

	pub fn height(mut self, height: f32) -> Self {
		self.height = height;
		self
	}

	/// How far to the side its code is, to read the end of a line that is longer than its room.
	pub fn slid(mut self, slid: Pixels) -> Self {
		self.slid = slid;
		self
	}
}

impl RenderOnce for CodeLine {
	fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let clear = gpui::transparent_black();
		// As deep as each block is in the code of the project.
		let block = if self.text.starts_with('\t') { TAB } else { 2 };
		if self.text.contains('\t') {
			let (text, places) = without_tabs(&self.text);
			let moved = |range: &Range<usize>| places[range.start]..places[range.end];
			self.text = text.into();
			self.tokens = self
				.tokens
				.iter()
				.map(|(at, it)| (moved(at), *it))
				.collect();
			self.words = self.words.iter().map(moved).collect();
			self.found = self.found.iter().map(|(at, it)| (moved(at), *it)).collect();
		}
		let (ground, gutter, number, sign, mark) = match self.change {
			LineChange::Same => (clear, clear, theme.number, None, clear),
			LineChange::Added => (
				theme.ok_line,
				theme.ok_gutter,
				theme.text_2,
				Some(("+", theme.ok_ink)),
				theme.ok_word,
			),
			LineChange::Removed => (
				theme.bad_line,
				theme.bad_gutter,
				theme.text_2,
				Some(("−", theme.bad_ink)),
				theme.bad_word,
			),
		};
		let (ground, gutter, number) = if self.lit {
			(theme.lit, clear, theme.accent_ink)
		} else if self.fails {
			(theme.bad_soft, clear, number)
		} else {
			(ground, gutter, number)
		};
		let (text, tokens, guide) = (self.text, self.tokens, theme.line_1);
		let slid = self.slid;
		let searched = |here: bool| theme.warn.opacity(if here { 0.5 } else { 0.22 });
		let marked: Vec<_> = self
			.words
			.iter()
			.map(|word| (word.clone(), mark))
			.chain(
				self.found
					.iter()
					.map(|(word, here)| (word.clone(), searched(*here))),
			)
			.collect();
		let (letters, height) = (code_size(), code_height(self.height));
		let code = canvas(
			move |bounds, window, _| {
				let runs = runs(&text, &tokens, theme);
				let indent = text.len() - text.trim_start_matches(' ').len();
				let shape = |text, runs: &[TextRun]| {
					window.text_system().shape_line(text, letters, runs, None)
				};
				let column = shape(" ".into(), &self::runs(" ", &[], theme)).width;
				(shape(text, &runs), column, indent, window.text_left(bounds))
			},
			move |bounds,
			      (line, column, indent, left): (ShapedLine, Pixels, usize, Pixels),
			      window,
			      cx| {
				let origin = point(left - slid, bounds.origin.y);
				let scale = window.scale_factor();
				if indent > 1 {
					let end = column * indent as f32 - px(3.);
					let guides = (0..)
						.map(|step| column * (block * step) as f32)
						.take_while(|x| *x < end);
					for x in guides {
						let bounds = gpui::Bounds::new(
							point(origin.x + x, origin.y),
							size(px(1.), bounds.size.height),
						);
						window.paint_quad(fill(bounds, guide));
					}
				}
				let whole = |metric: Pixels| (metric * scale).round() / scale;
				let (ascent, descent) = (whole(line.ascent), whole(line.descent));
				for (word, mark) in marked {
					let (start, end) = (line.x_for_index(word.start), line.x_for_index(word.end));
					let spare = (height - ascent - descent) / 2.;
					let top = (spare * scale).floor() / scale - px(2.);
					let bounds = gpui::Bounds::new(
						point(origin.x + start, origin.y + top),
						size(end - start, ascent + descent + px(4.)),
					);
					window.paint_quad(fill(bounds, mark).corner_radii(px(3.)));
				}
				// A line that can't be painted leaves its row empty; the next frame tries again.
				line.paint(origin, height, TextAlign::Left, None, window, cx)
					.ok();
			},
		);
		div()
			.relative()
			.flex()
			.h(height)
			.mono()
			.text_size(letters)
			.line_height(height)
			.bg(ground)
			.child(
				div()
					.flex_none()
					.flex()
					.w(px(62.))
					.mr(px(10.))
					.bg(gutter)
					.child(
						div()
							.flex_none()
							.w(px(44.))
							.pr(px(8.))
							.text_right()
							.text_size(letters - px(1.))
							.text_color(number)
							.child(self.number.to_string()),
					)
					.children(sign.map(|(sign, color)| {
						div().flex_1().text_center().text_color(color).child(sign)
					})),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					// Only to the sides: the mark of a word is a little higher than the line.
					.overflow_x_hidden()
					.when(self.change == LineChange::Removed, |code| {
						code.opacity(0.78)
					})
					.child(code.size_full()),
			)
			.when(self.lit, |line| line.child(note_edge(cx)))
	}
}

/// Something said about the lines over it, right under them. `mark` is whose words they are.
pub fn note(mark: impl IntoElement, cx: &App) -> Div {
	div()
		.relative()
		.pt(px(10.))
		.pr(px(12.))
		.pb(px(11.))
		.pl(px(72.))
		.bg(cx.theme().lit_note)
		.sans()
		.type_size(13., 19.)
		.child(note_edge(cx))
		.child(div().absolute().left(px(45.)).top(px(12.)).child(mark))
}

/// The stroke that joins a line with the note under it.
fn note_edge(cx: &App) -> Div {
	div()
		.absolute()
		.left_0()
		.top_0()
		.bottom_0()
		.w(px(3.))
		.bg(cx.theme().accent)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_tab_goes_up_to_the_next_column() {
		let (drawn, places) = without_tabs("\tlet é\t= 1;");
		assert_eq!(drawn, "    let é   = 1;");
		// The same letters, before and after.
		assert_eq!(&drawn[places[1]..places[4]], "let");
		assert_eq!(&drawn[places[8]..places[9]], "=");
		assert_eq!(code_columns("\tlet é\t"), 12);
	}
}
