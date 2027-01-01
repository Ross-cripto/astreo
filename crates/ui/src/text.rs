use std::sync::Arc;

use gpui::{
	App, Font, FontFallbacks, FontFeatures, FontWeight, Hsla, IntoElement, RenderOnce,
	SharedString, Styled, StyledText, Window, font, px,
};

pub const SANS: &str = "Geist";
pub const MONO: &str = "Ioskeley Mono Term";

/// The ways text is written, on any element.
pub trait TextExt: Styled + Sized {
	/// The text of the app: 13 px on lines of 16. Geist has no keys like ⌘, so the system's font draws them.
	fn sans(self) -> Self {
		let font = Font {
			fallbacks: Some(FontFallbacks::from_fonts(vec![".SystemUIFont".into()])),
			..font(SANS)
		};
		self.font(font).text_size(px(13.)).line_height(px(16.))
	}

	/// Code and paths.
	fn mono(self) -> Self {
		self.font_family(MONO)
	}

	/// Digits of the same width, for what changes in place or lines up.
	fn tabular(self) -> Self {
		self.font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
	}

	fn weight(self, weight: f32) -> Self {
		self.font_weight(FontWeight(weight))
	}

	/// Font size and line height, in that order.
	fn type_size(self, size: f32, line: f32) -> Self {
		self.text_size(px(size)).line_height(px(line))
	}
}

impl<T: Styled> TextExt for T {}

/// A paragraph made of pieces with their own weight and colour.
#[derive(IntoElement)]
pub struct Rich(Vec<Piece>);

pub fn rich(pieces: impl IntoIterator<Item = Piece>) -> Rich {
	Rich(pieces.into_iter().collect())
}

pub struct Piece {
	text: SharedString,
	weight: Option<f32>,
	color: Option<Hsla>,
	gap: f32,
}

pub fn piece(text: impl Into<SharedString>) -> Piece {
	Piece {
		text: text.into(),
		weight: None,
		color: None,
		gap: 0.,
	}
}

impl Piece {
	pub fn weight(mut self, weight: f32) -> Self {
		self.weight = Some(weight);
		self
	}

	pub fn color(mut self, color: Hsla) -> Self {
		self.color = Some(color);
		self
	}

	/// Room after the piece, in pixels, inside the line.
	pub fn gap(mut self, gap: f32) -> Self {
		self.gap = gap;
		self
	}
}

impl RenderOnce for Rich {
	fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
		let style = window.text_style();
		let size = f32::from(style.font_size.to_pixels(window.rem_size()));
		let mut text = String::new();
		let mut runs = Vec::new();
		for piece in self.0 {
			let mut run = style.to_run(piece.text.len());
			run.color = piece.color.unwrap_or(run.color);
			if let Some(weight) = piece.weight {
				run.font.weight = FontWeight(weight);
			}
			text.push_str(&piece.text);
			let mut space = run.clone();
			runs.push(run);
			// The room is a space as wide as asked: the last word keeps its shape, and the line can
			// end there.
			if piece.gap > 0. {
				let font = window.text_system().resolve_font(&space.font);
				let width = window.text_system().advance(font, px(size), ' ');
				let width = width.map_or(0., |width| f32::from(width.width));
				space.len = 1;
				space.letter_spacing = (piece.gap - width) / size;
				runs.push(space);
				text.push(' ');
			}
		}
		runs.retain(|run| run.len > 0);
		StyledText::new(text).with_runs(runs)
	}
}
