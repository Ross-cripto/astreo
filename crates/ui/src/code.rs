use std::{ops::Range, sync::Arc};

use gpui::{
	App, Div, Hsla, IntoElement, Pixels, RenderOnce, ShapedLine, SharedString, StyledText,
	TextAlign, TextRun, Window, canvas, div, fill, font, point, prelude::*, px, size,
};

use crate::{ActiveTheme, MONO, TextExt, Theme};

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
	let run = |len, color| TextRun {
		len,
		font: font(MONO),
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
		.text_size(px(size))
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
	/// How deep a line without code is.
	depth: usize,
	change: LineChange,
	lit: bool,
	height: f32,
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
		depth: 0,
		change: LineChange::default(),
		lit: false,
		height: 21.,
	}
}

impl CodeLine {
	/// What happened to the line, and which of its words are the change.
	pub fn change(mut self, change: LineChange, words: impl Into<Arc<[Range<usize>]>>) -> Self {
		(self.change, self.words) = (change, words.into());
		self
	}

	/// The spaces a line without code would start with, so the guides of its block go on.
	pub fn depth(mut self, depth: usize) -> Self {
		self.depth = depth;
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

	pub fn height(mut self, height: f32) -> Self {
		self.height = height;
		self
	}
}

const SIZE: Pixels = px(12.5);

impl RenderOnce for CodeLine {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let clear = gpui::transparent_black();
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
		} else {
			(ground, gutter, number)
		};
		let (text, tokens, guide) = (self.text, self.tokens, theme.line_1);
		let depth = self.depth;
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
		let height = px(self.height);
		let code = canvas(
			move |bounds, window, _| {
				let runs = runs(&text, &tokens, theme);
				let indent = (text.len() - text.trim_start_matches(' ').len()).max(depth);
				let shape = |text, runs: &[TextRun]| {
					window.text_system().shape_line(text, SIZE, runs, None)
				};
				let column = shape(" ".into(), &self::runs(" ", &[], theme)).width;
				(shape(text, &runs), column, indent, window.text_left(bounds))
			},
			move |bounds,
			      (line, column, indent, left): (ShapedLine, Pixels, usize, Pixels),
			      window,
			      cx| {
				let origin = point(left, bounds.origin.y);
				let scale = window.scale_factor();
				if indent > 1 {
					let end = column * indent as f32 - px(3.);
					let guides = (0..)
						.map(|step| column * (2 * step) as f32)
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
			.text_size(SIZE)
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
							.text_size(SIZE - px(1.))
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
