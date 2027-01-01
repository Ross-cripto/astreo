use std::time::Duration;

use gpui::{
	Animation, AnimationExt, App, BoxShadow, ElementId, Hsla, IntoElement, Pixels, RenderOnce,
	Rgba, SharedString, Transformation, Window, div, ease_out_quint, linear_color_stop,
	linear_gradient, percentage, prelude::*, px, svg, white,
};

use crate::{ActiveTheme, AgentMark, IconName, TileName, assets::ShapeName};

/// An icon with the colour of the text around it, unless it is given one.
#[derive(IntoElement)]
pub struct Icon {
	path: SharedString,
	size: Pixels,
	color: Option<Hsla>,
}

pub fn icon(name: IconName) -> Icon {
	Icon {
		path: name.path().into(),
		size: px(14.),
		color: None,
	}
}

impl Icon {
	pub fn size(mut self, size: f32) -> Self {
		self.size = px(size);
		self
	}

	pub fn color(mut self, color: Hsla) -> Self {
		self.color = Some(color);
		self
	}

	/// The width of the line, on the 16 by 16 grid. Without it, 1.3.
	pub fn stroke(mut self, width: f32) -> Self {
		self.path = format!("{}?stroke={width}", self.path).into();
		self
	}
}

impl RenderOnce for Icon {
	fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
		let color = self.color.unwrap_or_else(|| window.text_style().color);
		svg()
			.path(self.path)
			.flex_none()
			.size(self.size)
			.text_color(color)
	}
}

/// The arrow before something that opens. It points at it, and turns down while it is open.
#[derive(IntoElement)]
pub struct Arrow {
	id: ElementId,
	open: bool,
}

pub fn arrow(id: impl Into<ElementId>, open: bool) -> Arrow {
	Arrow {
		id: id.into(),
		open,
	}
}

impl RenderOnce for Arrow {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		// It only turns when it changes, not when it comes into sight.
		let known = window.use_keyed_state((self.id, "arrow"), cx, |_, _| (self.open, false));
		if known.read(cx).0 != self.open {
			known.update(cx, |known, _| *known = (self.open, true));
		}
		let turns = known.read(cx).1 && !cx.reduce_motion();
		let open = self.open;
		let turned = |share: f32| Transformation::rotate(percentage(share / 4.));
		let arrow = svg()
			.path(IconName::ChevronRight.path())
			.flex_none()
			.size(px(12.))
			.text_color(window.text_style().color);
		if !turns {
			return arrow
				.with_transformation(turned(f32::from(u8::from(open))))
				.into_any_element();
		}
		let turn = Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint());
		arrow
			.with_animation(("turn", usize::from(open)), turn, move |arrow, share| {
				arrow.with_transformation(turned(if open { share } else { 1. - share }))
			})
			.into_any_element()
	}
}

/// The mark of an agent, in its own colour.
pub fn agent_mark(agent: AgentMark, size: f32, dim: bool, cx: &App) -> impl IntoElement {
	let theme = cx.theme();
	let color = if agent == AgentMark::Claude {
		theme.clay
	} else {
		theme.text_1
	};
	svg()
		.path(agent.path())
		.flex_none()
		.size(px(size))
		.text_color(if dim { color.opacity(0.5) } else { color })
}

/// How a project looks: a drawing over two colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileLook {
	pub name: TileName,
	pub top: u32,
	pub bottom: u32,
}

impl TileLook {
	pub const ALL: [Self; 8] = [
		Self {
			name: TileName::Pot,
			top: 0x4a9c66,
			bottom: 0x2f7a4a,
		},
		Self {
			name: TileName::Bag,
			top: 0x5b86e0,
			bottom: 0x3a62bd,
		},
		Self {
			name: TileName::Calendar,
			top: 0x9a75dc,
			bottom: 0x7450b8,
		},
		Self {
			name: TileName::Picture,
			top: 0x7d8494,
			bottom: 0x5a606e,
		},
		Self {
			name: TileName::Stroke,
			top: 0xdd8350,
			bottom: 0xb25c2c,
		},
		Self {
			name: TileName::Plant,
			top: 0x62a84f,
			bottom: 0x3f7d33,
		},
		Self {
			name: TileName::Notebook,
			top: 0xc99a3a,
			bottom: 0x9a7220,
		},
		Self {
			name: TileName::Clock,
			top: 0x3fa3a0,
			bottom: 0x267a78,
		},
	];
}

/// The square that stands for a project.
#[derive(IntoElement)]
pub struct Tile {
	look: TileLook,
	size: f32,
}

pub fn tile(look: TileLook, size: f32) -> Tile {
	Tile { look, size }
}

impl RenderOnce for Tile {
	fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
		let color = |rgb: u32| -> Hsla { Rgba::from(gpui::rgb(rgb)).into() };
		let edge = BoxShadow::new(px(0.), px(0.), white().opacity(0.22))
			.spread_radius(px(0.5))
			.inset();
		div()
			.flex_none()
			.flex()
			.items_center()
			.justify_center()
			.size(px(self.size))
			.rounded(px((self.size * 0.28).round()))
			.bg(linear_gradient(
				180.,
				linear_color_stop(color(self.look.top), 0.),
				linear_color_stop(color(self.look.bottom), 1.),
			))
			.shadow(vec![edge])
			.child(
				svg()
					.path(self.look.name.path())
					.size(px((self.size * 0.68).round()))
					.text_color(white()),
			)
	}
}

/// A full circle with its tick: something finished.
pub fn done_ring(cx: &App) -> impl IntoElement {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.justify_center()
		.size(px(14.))
		.rounded_full()
		.bg(theme.ok)
		.child(
			svg()
				.path(ShapeName::Done.path())
				.size(px(14.))
				.text_color(theme.pane),
		)
}
