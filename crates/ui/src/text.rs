use std::sync::Arc;

use gpui::{
	Font, FontFallbacks, FontFeatures, FontWeight, HighlightStyle, Hsla, SharedString, Styled,
	StyledText, font, px,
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

/// One paragraph whose pieces have their own weight and colour.
pub fn rich<T: Into<SharedString>>(
	pieces: impl IntoIterator<Item = (T, Option<f32>, Option<Hsla>)>,
) -> StyledText {
	let mut text = String::new();
	let mut highlights = Vec::new();
	for (piece, weight, color) in pieces {
		let start = text.len();
		text.push_str(&piece.into());
		highlights.push((
			start..text.len(),
			HighlightStyle {
				color,
				font_weight: weight.map(FontWeight),
				..Default::default()
			},
		));
	}
	StyledText::new(text).with_highlights(highlights)
}
