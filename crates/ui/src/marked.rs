use std::ops::Range;

use gpui::{
	App, Bounds, HighlightStyle, IntoElement, RenderOnce, SharedString, StyledText, Window, canvas,
	div, fill, point, prelude::*, px, size,
};

use crate::ActiveTheme;

/// A name in one line, with what was found of it lit.
#[derive(IntoElement)]
pub struct Marked {
	text: SharedString,
	marks: Vec<Range<usize>>,
}

/// `marks` are bytes of `text`, in order.
pub fn marked(text: impl Into<SharedString>, marks: Vec<Range<usize>>) -> Marked {
	Marked {
		text: text.into(),
		marks,
	}
}

impl RenderOnce for Marked {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let (ink, soft) = (theme.accent_ink, theme.accent_soft);
		let lit = self
			.marks
			.iter()
			.map(|mark| (mark.clone(), HighlightStyle::color(ink)));
		// What the letters take, which is more than their line when it is tight.
		let height = (window.text_style().font_size.to_pixels(window.rem_size()) * 1.3).round();
		let text = StyledText::new(self.text).with_highlights(lit);
		let layout = text.layout().clone();
		let marks = self.marks;
		div()
			.relative()
			.min_w_0()
			.child(
				canvas(
					|_, _, _| (),
					move |_, _, window, _| {
						let line = layout.bounds();
						for mark in marks {
							// What was cut at the end has no place.
							let Some(start) = layout.position_for_index(mark.start) else {
								continue;
							};
							let end = layout
								.position_for_index(mark.end)
								.map_or(line.right(), |end| end.x);
							let ground = Bounds::new(
								point(start.x, line.center().y - height / 2.),
								size(end - start.x, height),
							);
							window.paint_quad(fill(ground, soft).corner_radii(px(3.)));
						}
					},
				)
				.absolute()
				.size_full(),
			)
			.child(div().truncate().child(text))
	}
}
