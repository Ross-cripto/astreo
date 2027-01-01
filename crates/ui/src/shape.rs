use gpui::{App, BoxShadow, Div, Hsla, div, prelude::*, px};

use crate::{
	ActiveTheme,
	backdrop::{Backdrop, faint},
};

/// A line of one pixel inside the edge, under what the box holds.
pub(crate) fn edge(color: Hsla) -> Vec<BoxShadow> {
	vec![
		BoxShadow::new(px(0.), px(0.), color)
			.spread_radius(px(1.))
			.inset(),
	]
}

/// A pane of the main area. Only the pane in use is `focused`.
pub fn pane(focused: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let line = if focused {
		theme.focus_ring
	} else {
		theme.line_1
	};
	let pane = div()
		.relative()
		.min_w_0()
		.min_h_0()
		.flex()
		.flex_col()
		.overflow_hidden()
		.rounded(px(12.));
	match cx.try_global::<Backdrop>() {
		None | Some(Backdrop::Plain) => pane.bg(theme.pane).shadow(edge(line)),
		Some(Backdrop::Clear) => pane.shadow(edge(line)),
		Some(Backdrop::Faint(drawing)) => pane.child(faint(drawing.clone(), line)),
	}
}

/// A box inside a pane.
pub fn card(cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.rounded(px(12.))
		.bg(theme.card)
		.shadow(edge(theme.line_1))
}

/// What floats over the rest, with its shadow.
pub fn float(cx: &App) -> Div {
	let theme = cx.theme();
	div().bg(theme.float).shadow(theme.shadow.to_vec())
}
