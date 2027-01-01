use std::time::{Duration, Instant};

use gpui::{
	App, BoxShadow, Div, ElementId, Hsla, IntoElement, Pixels, RenderOnce, Rgba, SharedString,
	Transformation, Window, div, linear_color_stop, linear_gradient, percentage, prelude::*, px,
	svg, white,
};

use crate::{ActiveTheme, AgentMark, IconName, ServiceMark, TileName, assets::ShapeName};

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

/// The arrow of something that opens in its place: it points at it while it is closed and down once
/// it is open.
#[derive(IntoElement)]
pub struct Arrow {
	id: ElementId,
	open: bool,
	size: f32,
}

pub fn arrow(id: impl Into<ElementId>, open: bool, size: f32) -> Arrow {
	Arrow {
		id: id.into(),
		open,
		size,
	}
}

const TURN: Duration = Duration::from_millis(120);

impl RenderOnce for Arrow {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let turned = window.use_keyed_state(self.id, cx, |_, _| (self.open, None::<Instant>));
		let since = turned.update(cx, |(open, since), _| {
			if *open != self.open {
				(*open, *since) = (self.open, Some(Instant::now()));
			}
			*since
		});
		let passed = since
			.filter(|_| !cx.reduce_motion())
			.map(|since| since.elapsed().as_secs_f32() / TURN.as_secs_f32())
			.filter(|passed| *passed < 1.);
		let color = window.text_style().color;
		let arrow = |name: IconName| {
			svg()
				.path(name.path())
				.flex_none()
				.size(px(self.size))
				.text_color(color)
		};
		let Some(passed) = passed else {
			return arrow(if self.open {
				IconName::ChevronDown
			} else {
				IconName::ChevronRight
			});
		};
		window.request_animation_frame();
		let left = (1. - passed).powi(3);
		let turn = if self.open { 1. - left } else { left };
		arrow(IconName::ChevronRight)
			.with_transformation(Transformation::rotate(percentage(turn / 4.)))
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

/// The mark of a service, in the colour of the text.
pub fn service_mark(service: ServiceMark, size: f32, cx: &App) -> impl IntoElement {
	svg()
		.path(service.path())
		.flex_none()
		.size(px(size))
		.text_color(cx.theme().text_1)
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

/// The person, where the projects have their tile and the bots their face.
pub fn person_face(size: f32, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.size(px(size))
		.rounded_full()
		.bg(theme.fill_3)
		.shadow(crate::edge(theme.line_3))
		.child(
			svg()
				.path(ShapeName::Person.path())
				.size(px(size))
				.text_color(theme.text_1),
		)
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
