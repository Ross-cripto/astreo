use std::f32::consts::PI;

use gpui::{App, BoxShadow, Div, Hsla, PathBuilder, canvas, div, point, prelude::*, px};

use crate::{
	ActiveTheme,
	backdrop::{Backdrop, faint},
};

/// A line of one pixel inside the edge, under what the box holds.
pub fn edge(color: Hsla) -> Vec<BoxShadow> {
	vec![
		BoxShadow::new(px(0.), px(0.), color)
			.spread_radius(px(1.))
			.inset(),
	]
}

/// What is chosen among pictures: a line around it with some air between. It goes inside a
/// `relative` box that lets it out, with the radius of the box.
pub fn ring(radius: f32, color: Hsla) -> Div {
	div()
		.absolute()
		.inset(px(-4.))
		.rounded(px(radius + 4.))
		.border_2()
		.border_color(color)
}

/// The edge of a place for something that is not there yet. It goes inside a `relative` box, with its
/// radius.
pub fn dashes(radius: f32, color: Hsla) -> impl IntoElement {
	canvas(
		|_, _, _| (),
		move |bounds, (), window, _| {
			let (left, top) = (bounds.left() + px(0.5), bounds.top() + px(0.5));
			let (right, bottom) = (bounds.right() - px(0.5), bounds.bottom() - px(0.5));
			let round = px(radius - 0.5);
			let length = 2. * f32::from(right - left + bottom - top - round * 4.)
				+ 2. * PI * f32::from(round);
			// A whole number of them, so the end meets the start.
			let each = length / (length / 5.).round().max(1.);
			let mut path =
				PathBuilder::stroke(px(1.)).dash_array(&[px(each * 0.6), px(each * 0.4)]);
			let radii = point(round, round);
			path.move_to(point(left + round, top));
			path.line_to(point(right - round, top));
			path.arc_to(radii, px(0.), false, true, point(right, top + round));
			path.line_to(point(right, bottom - round));
			path.arc_to(radii, px(0.), false, true, point(right - round, bottom));
			path.line_to(point(left + round, bottom));
			path.arc_to(radii, px(0.), false, true, point(left, bottom - round));
			path.line_to(point(left, top + round));
			path.arc_to(radii, px(0.), false, true, point(left + round, top));
			if let Ok(path) = path.build() {
				window.paint_path(path, color);
			}
		},
	)
	.absolute()
	.inset_0()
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
