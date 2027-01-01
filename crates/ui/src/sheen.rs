use std::time::Duration;

use gpui::{
	AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
	LayoutId, MovingSheen, Pixels, Sheen as Band, Window, point, px,
};

use crate::ActiveTheme;

/// Text at work: a band of light crosses it from one side to the other.
///
/// The window moves the band by itself, so a list of tasks at work costs no rendering.
pub struct Sheen {
	text: AnyElement,
}

pub fn sheen(text: impl IntoElement) -> Sheen {
	Sheen {
		text: text.into_any_element(),
	}
}

const ANGLE: f32 = 100.;
const PERIOD: Duration = Duration::from_millis(2600);
/// Where the middle of the band starts and ends, in widths of the text's box, and where it rests
/// for who asked for less motion.
const START: f32 = -0.34;
const END: f32 = 1.82;
const STILL: f32 = 0.62;

impl Element for Sheen {
	type RequestLayoutState = ();
	type PrepaintState = ();

	fn id(&self) -> Option<ElementId> {
		None
	}

	fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
		None
	}

	fn request_layout(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		window: &mut Window,
		cx: &mut App,
	) -> (LayoutId, ()) {
		(self.text.request_layout(window, cx), ())
	}

	fn prepaint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		_: Bounds<Pixels>,
		_: &mut (),
		window: &mut Window,
		cx: &mut App,
	) {
		self.text.prepaint(window, cx);
	}

	fn paint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		_: &mut (),
		window: &mut Window,
		cx: &mut App,
	) {
		let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
		let center = |share: f32| point(bounds.origin.x + px(width * share), bounds.center().y);
		// The band is part of a gradient 2.2 times as wide as the text, where it takes 12 % on each side.
		let (sin, cos) = ANGLE.to_radians().sin_cos();
		let half_width = px((width * 2.2 * sin.abs() + height * cos.abs()) * 0.12);
		let band = |share| Band::new(cx.theme().text_1, center(share), half_width, ANGLE);
		let light = if cx.reduce_motion() {
			band(STILL).into()
		} else {
			MovingSheen::new(band(START), center(END), PERIOD).with_max_fps(60.)
		};
		window.with_sheen(light, |window| self.text.paint(window, cx));
	}
}
