use std::sync::Arc;

use gpui::{
	App, Font, FontFallbacks, FontFeatures, FontWeight, Hsla, IntoElement, RenderOnce,
	SharedString, Styled, StyledText, Window, font, px, rems,
};

use crate::code_look::code_family;

pub const SANS: &str = "Geist";
pub const MONO: &str = "Ioskeley Mono Term";

/// What a window takes as a rem, until the person wants other text.
const REM: f32 = 16.;
/// The size of the text as it is drawn.
const TEXT: f32 = 13.;

/// Makes the text of a window as big as if its usual size was `size`.
pub fn set_text_size(size: f32, window: &mut Window) {
	let rem = px(REM * size / TEXT);
	if window.rem_size() != rem {
		window.set_rem_size(rem);
		window.refresh();
	}
}

/// How many times bigger than drawn the text of a window is.
pub(crate) fn text_scale(window: &Window) -> f32 {
	f32::from(window.rem_size()) / REM
}

/// The ways text is written, on any element.
pub trait TextExt: Styled + Sized {
	/// The text of the app: 13 px on lines of 16. Geist has no keys like ⌘, so the system's font draws them.
	fn sans(self) -> Self {
		let font = Font {
			fallbacks: Some(FontFallbacks::from_fonts(vec![".SystemUIFont".into()])),
			..font(SANS)
		};
		self.font(font).type_size(13., 16.)
	}

	/// Code and paths.
	fn mono(self) -> Self {
		self.font_family(code_family())
	}

	/// Digits of the same width, for what changes in place or lines up.
	fn tabular(self) -> Self {
		self.font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
	}

	fn weight(self, weight: f32) -> Self {
		self.font_weight(FontWeight(weight))
	}

	/// Font size and line height, in that order. They grow with the size the person chose, as do the
	/// pixels of [`TextExt::text_px`].
	fn type_size(self, size: f32, line: f32) -> Self {
		self.text_px(size).line_height(rems(line / REM))
	}

	fn text_px(self, size: f32) -> Self {
		self.text_size(rems(size / REM))
	}

	/// What goes beside something else and weighs less.
	fn small(self) -> Self {
		self.text_px(12.)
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

#[cfg(test)]
mod tests {
	use gpui::{Context, ListAlignment, ListState, Render, TestAppContext, div, list};

	use super::*;

	struct Lines(ListState);

	impl Render for Lines {
		fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
			let line = |_, _: &mut Window, _: &mut App| div().h(rems(1.)).into_any_element();
			list(self.0.clone(), line).size_full()
		}
	}

	#[gpui::test]
	fn a_list_is_as_tall_as_its_text_of_now(cx: &mut TestAppContext) {
		let state = ListState::new(9, ListAlignment::Top, px(0.)).measure_all();
		let (_, cx) = cx.add_window_view(|_, _| Lines(state.clone()));
		let line = |at| state.bounds_for_item(at).map(|bounds| bounds.size.height);
		assert_eq!(line(3), Some(px(16.)));
		cx.update(|window, _| set_text_size(TEXT * 2., window));
		cx.run_until_parked();
		assert_eq!(line(3), Some(px(32.)));
	}
}
