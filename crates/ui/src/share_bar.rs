use gpui::{App, Div, Hsla, SharedString, div, prelude::*, px, relative};

use crate::{ActiveTheme, TextExt};

/// How much something is next to the one that is most, from 0 to 1.
pub fn share_bar(share: f32, color: Hsla) -> Div {
	div()
		.w(relative(share.clamp(0., 1.)))
		// What is not zero is seen.
		.min_w(px(2.))
		.h(px(10.))
		.rounded_r(px(4.))
		.bg(color)
}

/// What a colour of a chart is and, if it has one, its figure.
pub fn legend(
	color: Hsla,
	name: impl Into<SharedString>,
	figure: Option<SharedString>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(7.))
		.type_size(13., 18.)
		.whitespace_nowrap()
		.text_color(theme.text_2)
		.child(div().flex_none().size(px(9.)).rounded(px(2.)).bg(color))
		.child(
			div().flex().gap(px(7.)).child(name.into()).children(
				figure.map(|figure| div().tabular().text_color(theme.text_1).child(figure)),
			),
		)
}
