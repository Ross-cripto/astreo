//! The picture as it shows through the window: whole, and through the glass that holds what is
//! around the screen.

use std::sync::Arc;

use gpui::{
	App, Bounds, ContentMask, Corners, Edges, Entity, Hsla, IntoElement, PaintGlass, Pixels, Point,
	RenderImage, Styled, Window, canvas, fill, linear_color_stop, linear_gradient_stops, point, px,
	size, solid_background,
};

use super::{Developed, catalog::Place};
use crate::{AppState, chrome::BAR};

/// Glass over the picture.
#[derive(Clone, Copy)]
pub struct Glass {
	pub blur: f32,
	pub saturation: f32,
	/// How much its own colour hides of what is behind.
	pub hides: f32,
}

/// Around the screen; each picture says how much it hides.
pub const FRAME: Glass = Glass {
	blur: 26.,
	saturation: 1.2,
	hides: 0.,
};
pub const MENU: Glass = Glass {
	blur: 34.,
	saturation: 1.3,
	hides: 0.84,
};
pub const GALLERY: Glass = Glass {
	blur: 36.,
	saturation: 1.3,
	hides: 0.76,
};

/// From the edges of the window to what the screen fills.
pub fn around(state: &AppState) -> Edges<Pixels> {
	Edges {
		top: px(BAR),
		right: px(6.),
		bottom: px(6.),
		left: px(if state.sidebar_open { 258. } else { 2. }),
	}
}

/// What goes under everything in the window, on the screens where the picture shows whole.
pub fn behind(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement + use<>> {
	let state = state.read(cx);
	let picture = state
		.behind
		.shown()
		.filter(|_| state.shows_whole())?
		.clone();
	let around = around(state);
	Some(
		canvas(
			|_, _, _| {},
			move |bounds, (), window, _| {
				picture.paint(window);
				let screen = Bounds::from_corners(
					bounds.origin + point(around.left, around.top),
					bounds.bottom_right() - point(around.right, around.bottom),
				);
				window.paint_glass(PaintGlass {
					bounds,
					corner_radii: Corners::default(),
					hole: Some((screen, Corners::all(px(12.)))),
					blur_radius: px(FRAME.blur),
					saturation: FRAME.saturation,
					tint: picture.look.base(picture.dark).opacity(picture.look.frame),
					mask: solid_background(gpui::black()),
				});
			},
		)
		.absolute()
		.inset_0(),
	)
}

/// What floats over the screen stands on this. Without a picture it is plain `ground`.
pub fn sheet(
	state: &Entity<AppState>,
	glass: Glass,
	radius: f32,
	ground: Hsla,
	cx: &App,
) -> impl IntoElement + use<> {
	let picture = state.read(cx).behind.shown().cloned();
	canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			let corner_radii = Corners::all(px(radius));
			let Some(picture) = picture else {
				window.paint_quad(fill(bounds, ground).corner_radii(corner_radii));
				return;
			};
			// Again under the glass, so it does not take the shadow of what it holds.
			let mask = ContentMask::rounded(bounds, corner_radii);
			window.with_content_mask(Some(mask), |window| picture.paint(window));
			window.paint_glass(PaintGlass {
				bounds,
				corner_radii,
				hole: None,
				blur_radius: px(glass.blur),
				saturation: glass.saturation,
				tint: picture.look.sheet(picture.dark).opacity(glass.hides),
				mask: solid_background(gpui::black()),
			});
		},
	)
	.absolute()
	.inset_0()
}

impl Developed {
	/// The picture and its veil over the whole window.
	fn paint(&self, window: &mut Window) {
		let bounds = Bounds::new(Point::default(), window.viewport_size());
		let base = self.look.base(self.dark);
		window.paint_quad(fill(bounds, base));
		paint_image(self.look.place.of(&self.whole, bounds), &self.whole, window);
		let height = bounds.size.height.max(px(1.));
		let stops: Vec<_> = self
			.look
			.veil
			.stops()
			.iter()
			.map(|&(at, hides)| linear_color_stop(base.opacity(hides), px(at) / height))
			.collect();
		if !stops.is_empty() {
			window.paint_quad(fill(bounds, linear_gradient_stops(180., &stops)));
		}
	}
}

impl Place {
	pub(super) fn of(self, picture: &RenderImage, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
		let (by_top, top) = match self {
			Self::Cover(by_top) => (by_top, px(0.)),
			Self::Below(top) => (0., px(top)),
		};
		let room = Bounds::new(
			bounds.origin + point(px(0.), top),
			size(bounds.size.width, (bounds.size.height - top).max(px(1.))),
		);
		cover(picture, room, (0.5, by_top))
	}
}

/// The place of a picture that covers `room`, with what does not fit out in these proportions by the
/// left and by the top.
fn cover(picture: &RenderImage, room: Bounds<Pixels>, out: (f32, f32)) -> Bounds<Pixels> {
	let pixels = picture.size(0).map(|side| side.0.max(1) as f32);
	let scale = (room.size.width / pixels.width).max(room.size.height / pixels.height);
	let covers = size(scale * pixels.width, scale * pixels.height);
	let free = room.size - covers;
	Bounds::new(
		room.origin + point(free.width * out.0, free.height * out.1),
		covers,
	)
}

pub(super) fn paint_image(place: Bounds<Pixels>, picture: &Arc<RenderImage>, window: &mut Window) {
	// It only fails when the graphics card has no room left, and then there is nothing to see.
	let _ = window.paint_image_unsnapped(place, picture.clone(), 0);
}
