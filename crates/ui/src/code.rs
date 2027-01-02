use std::{ops::Range, sync::Arc};

use gpui::{
	App, Div, Hsla, IntoElement, Pixels, RenderOnce, ShapedLine, SharedString, StyledText,
	TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::{
	ActiveTheme, CodeRow, TextExt, Theme,
	code_look::{code_font, code_scale, code_size},
	code_view::Shown,
	spell::spell_text,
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
	let (text, places) = spell_text(text.into());
	let tokens: Vec<_> = tokens
		.iter()
		.map(|(range, token)| (places.range_to_shown(range), *token))
		.collect();
	let runs = runs(&text, &tokens, cx.theme());
	StyledText::new(text).with_runs(runs)
}

/// More letters than fit in any window. A command can carry a whole file in it.
const INLINE: usize = 1000;

/// A name from the code inside a sentence.
pub fn inline_code(text: impl Into<SharedString>, size: f32, cx: &App) -> Div {
	let theme = cx.theme();
	let mut text = text.into();
	if let Some((end, _)) = text.char_indices().nth(INLINE) {
		text = format!("{}…", &text[..end]).into();
	}
	div()
		.mono()
		.text_px(size)
		.px(px(5.))
		.py(px(1.))
		.rounded(px(5.))
		.bg(theme.fill_2)
		.text_color(theme.text_1)
		.whitespace_nowrap()
		.child(spell_text(text).0)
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
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let clear = gpui::transparent_black();
		let shown = Shown::new(CodeRow {
			text: self.text,
			tokens: self.tokens.to_vec(),
			words: self.words.to_vec(),
			..CodeRow::default()
		});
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
		let (slid, guide) = (self.slid, theme.line_1);
		let searched = |here: bool| theme.warn.opacity(if here { 0.5 } else { 0.22 });
		let found = self.found.iter();
		let found = found.map(|(at, here)| (shown.places.range_to_shown(at), searched(*here)));
		let words = shown.words.iter().map(|word| (word.clone(), mark));
		let marked: Vec<_> = words.chain(found).collect();
		let (indent, step) = (shown.indent, shown.step);
		let (letters, height) = (code_size(), code_height(self.height));
		let code = canvas(
			move |bounds, window, _| {
				let shape = |text: SharedString, tokens: &[(Range<usize>, Token)]| {
					let runs = runs(&text, tokens, theme);
					window.text_system().shape_line(text, letters, &runs, None)
				};
				let column = shape(" ".into(), &[]).width;
				let mut x = -slid;
				let mut bits = Vec::new();
				for piece in &shown.pieces {
					if x > bounds.size.width {
						break;
					}
					let known = piece.plain.then(|| column * piece.text.len() as f32);
					if known.is_some_and(|width| x + width < px(0.)) {
						x += known.unwrap_or_default();
						continue;
					}
					let line = shape(piece.text.clone(), &piece.tokens);
					let width = known.unwrap_or(line.width);
					bits.push((x, piece.start, line));
					x += width;
				}
				(bits, column, window.text_left(bounds))
			},
			move |bounds,
			      (bits, column, left): (Vec<(Pixels, usize, ShapedLine)>, Pixels, Pixels),
			      window,
			      cx| {
				let scale = window.scale_factor();
				if indent > 1 {
					let end = (column * indent as f32 - px(3.)).min(slid + bounds.size.width);
					let guides = (0..)
						.map(|at| column * (step * at) as f32)
						.skip_while(|x| *x < slid - px(1.))
						.take_while(|x| *x < end);
					for x in guides {
						let bounds = gpui::Bounds::new(
							point(left - slid + x, bounds.origin.y),
							size(px(1.), bounds.size.height),
						);
						window.paint_quad(fill(bounds, guide));
					}
				}
				let whole = |metric: Pixels| (metric * scale).round() / scale;
				for (x, start, line) in bits {
					let origin = point(left + x, bounds.origin.y);
					let (ascent, descent) = (whole(line.ascent), whole(line.descent));
					let here = start..start + line.len();
					let marked = marked.iter();
					for (word, mark) in
						marked.filter(|(word, _)| word.start < here.end && word.end > start)
					{
						let from = line.x_for_index(word.start.max(start) - start);
						let to = line.x_for_index(word.end.min(here.end) - start);
						let spare = (height - ascent - descent) / 2.;
						let top = (spare * scale).floor() / scale - px(2.);
						let bounds = gpui::Bounds::new(
							point(origin.x + from, origin.y + top),
							size(to - from, ascent + descent + px(4.)),
						);
						window.paint_quad(fill(bounds, *mark).corner_radii(px(3.)));
					}
					// A line that can't be painted leaves its row empty; the next frame tries again.
					line.paint(origin, height, TextAlign::Left, None, window, cx)
						.ok();
				}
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
