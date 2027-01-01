//! What a pane stands on when there is a picture behind the window.

use std::sync::Arc;

use gpui::{
	App, Bounds, Corners, Edges, Global, IntoElement, Pixels, Point, RenderImage, Styled, Window,
	canvas, fill, linear_color_stop, linear_gradient_stops, point, px, size,
};

use crate::{ActiveTheme, shape::edge};

/// What is under the content of every pane.
#[derive(Clone, Default, PartialEq)]
pub enum Backdrop {
	/// The colour of a pane.
	#[default]
	Plain,
	/// Nothing: the picture behind the window shows as it is.
	Clear,
	/// A faint drawing at the foot of each pane, to work over it.
	Faint(Faint),
}

#[derive(Clone, PartialEq)]
pub struct Faint {
	/// Already as faint as it has to look.
	pub picture: Arc<RenderImage>,
	/// Its width, for a pane one wide.
	pub width: f32,
	/// Which point of it meets the same point of the pane, from 0 to 1.
	pub anchor: Point<f32>,
	/// Around the panes. One that fills what is left stands a little over the page; several are on it.
	pub around: Edges<Pixels>,
}

impl Global for Backdrop {}

/// Changes what every pane stands on.
pub fn set_backdrop(backdrop: Backdrop, cx: &mut App) {
	if cx.try_global::<Backdrop>().unwrap_or(&Backdrop::Plain) != &backdrop {
		cx.set_global(backdrop);
		cx.refresh_windows();
	}
}

/// Where the drawing starts to fade and where it ends, from the foot of the pane.
const FADE: (f32, f32) = (0.34, 0.84);

/// The ground of a pane, its drawing and its edge.
pub(crate) fn faint(backdrop: Faint, edge_color: gpui::Hsla) -> impl IntoElement {
	canvas(
		|_, _, _| {},
		move |bounds, (), window, cx| {
			let corners = Corners::all(px(12.));
			let ground = ground(bounds, &backdrop.around, window, cx);
			window.paint_quad(fill(bounds, ground).corner_radii(corners));
			let picture = backdrop.place(bounds);
			// A full atlas leaves the pane plain, which still works.
			let _ = window.paint_image(
				picture,
				picture,
				Corners::default(),
				backdrop.picture.clone(),
				0,
				false,
			);
			let fade = linear_gradient_stops(
				0.,
				&[
					linear_color_stop(ground.opacity(0.), FADE.0),
					linear_color_stop(ground, FADE.1),
				],
			);
			window.paint_quad(fill(bounds, fade).corner_radii(corners));
			window.paint_inset_shadows(bounds, corners, &edge(edge_color));
		},
	)
	.absolute()
	.inset_0()
}

fn ground(pane: Bounds<Pixels>, around: &Edges<Pixels>, window: &Window, cx: &App) -> gpui::Hsla {
	let theme = cx.theme();
	let alone = pane.left() <= around.left + px(1.)
		&& pane.right() >= window.viewport_size().width - around.right - px(1.);
	if theme.is_dark && !alone {
		theme.page
	} else {
		theme.pane
	}
}

impl Faint {
	fn place(&self, pane: Bounds<Pixels>) -> Bounds<Pixels> {
		let pixels = self.picture.size(0);
		let width = pane.size.width * self.width;
		let height = width * (pixels.height.0 as f32 / pixels.width.0.max(1) as f32);
		let free = (pane.size.width - width, pane.size.height - height);
		Bounds::new(
			pane.origin + point(free.0 * self.anchor.x, free.1 * self.anchor.y),
			size(width, height),
		)
	}
}
