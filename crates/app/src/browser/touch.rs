//! What a bot touches on its page, and its pointer with its name.

use std::rc::Rc;

use astreo_engine::browser::Touch;
use astreo_ui::TextExt;
use gpui::{
	App, Bounds, Div, Hsla, LineJoin, PathBuilder, PathStyle, Pixels, Point, SharedString,
	StrokeOptions, Window, canvas, div, point, prelude::*, px, white,
};

/// How a bot is told apart on its page.
#[derive(Clone)]
pub struct Mark {
	pub name: SharedString,
	pub color: Hsla,
	/// What is read over that colour.
	pub ink: Hsla,
}

/// The tip of the pointer, from the corner of its drawing.
const TIP: f32 = 2.;

/// `zoom` is how big a pixel of the page is in the window, and what goes over it too.
pub(super) fn touch(touch: Touch, mark: &Mark, zoom: f32) -> Div {
	let long = |value: f64| px(value as f32 * zoom);
	let own = |value: f32| px(value * zoom);
	let place = touch.place;
	// In whole halves, as a line that isn't of whole pixels is drawn wider.
	let line = px((4. * zoom).floor() / 2.);
	let outline = div()
		.absolute()
		.left(long(place.x) - line)
		.top(long(place.y) - line)
		.w(long(place.width) + line * 2.)
		.h(long(place.height) + line * 2.)
		.rounded(long(touch.radius) + line)
		.border(line)
		.border_color(mark.color);
	let color = mark.color;
	let pointer = canvas(
		|_, _, _| {},
		move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
			arrow(bounds.origin, zoom, color, window);
		},
	)
	.flex_none()
	.w(own(20.))
	.h(own(22.));
	let name = div()
		.flex_none()
		.mt(own(15.))
		.ml(own(-3.))
		.px(own(8.))
		.rounded(own(6.))
		.bg(mark.color)
		.text_color(mark.ink)
		.sans()
		.type_size(13. * zoom, 22. * zoom)
		.weight(600.)
		.child(mark.name.clone());
	div().absolute().inset_0().child(outline).child(
		div()
			.absolute()
			.left(long(touch.at.x) - own(TIP))
			.top(long(touch.at.y) - own(TIP))
			.flex()
			.items_start()
			.child(pointer)
			.child(name),
	)
}

fn arrow(origin: Point<Pixels>, zoom: f32, color: Hsla, window: &mut Window) {
	const SHAPE: [(f32, f32); 4] = [(2., 2.), (7.5, 18.), (10.5, 11.5), (17., 9.)];
	let corners: Rc<[Point<Pixels>]> = SHAPE
		.iter()
		.map(|(x, y)| origin + point(px(x * zoom), px(y * zoom)))
		.collect();
	let draw = |mut path: PathBuilder, color: Hsla, window: &mut Window| {
		path.move_to(corners[0]);
		for corner in &corners[1..] {
			path.line_to(*corner);
		}
		path.close();
		if let Ok(path) = path.build() {
			window.paint_path(path, color);
		}
	};
	draw(PathBuilder::fill(), color, window);
	let mut line = PathBuilder::default();
	line.style = PathStyle::Stroke(StrokeOptions {
		line_width: 1.8 * zoom,
		line_join: LineJoin::Round,
		..StrokeOptions::default()
	});
	draw(line, white(), window);
}
