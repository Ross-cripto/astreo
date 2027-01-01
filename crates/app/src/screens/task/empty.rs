//! A view of the panel while there is nothing in it: a sketch of what will be there, and a few words.

use astreo_ui::{ActiveTheme, TextExt};
use gpui::{App, Div, Hsla, SharedString, div, prelude::*, px};

use crate::text::terminal as text;

/// What goes in the middle of an empty view.
pub fn column() -> Div {
	div()
		.size_full()
		.flex()
		.flex_col()
		.items_center()
		.justify_center()
		.px(px(30.))
		.pb(px(26.))
		.text_center()
}

pub fn title(words: impl Into<SharedString>) -> Div {
	div()
		.mt(px(20.))
		.type_size(15., 22.)
		.weight(500.)
		.child(words.into())
}

pub fn subtitle(words: impl Into<SharedString>, cx: &App) -> Div {
	div()
		.mt(px(3.))
		.type_size(13., 19.)
		.text_color(cx.theme().text_2)
		.child(words.into())
}

/// A word, or a number, that is not there yet.
fn bar(width: f32, color: Hsla) -> Div {
	div()
		.flex_none()
		.w(px(width))
		.h(px(8.))
		.rounded(px(4.))
		.bg(color)
}

/// No file has changed. `doing` is what its agent is at, if it is at work.
pub fn changes(doing: Option<String>, cx: &App) -> Div {
	let theme = cx.theme();
	let lines = [(96., false), (140., true), (112., true), (70., false)];
	let sketch = lines.map(|(width, added)| {
		let color = if added { theme.ok_word } else { theme.line_1 };
		div()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(20.))
			.px(px(10.))
			.rounded(px(4.))
			.when(added, |line| line.bg(theme.ok_line))
			.child(bar(12., theme.line_1))
			.child(bar(width, color))
	});
	column()
		.child(
			div()
				.w(px(210.))
				.flex()
				.flex_col()
				.gap(px(2.))
				.children(sketch),
		)
		.child(title(text::nothing_touched(cx)))
		.children(doing.map(|doing| subtitle(doing, cx)))
}

/// A line of a pixel and a half inside the edge.
fn edge(color: Hsla) -> Vec<gpui::BoxShadow> {
	let edge = gpui::BoxShadow::new(px(0.), px(0.), color);
	vec![edge.spread_radius(px(1.5)).inset()]
}

/// There is nothing to tell yet.
pub fn audit(cx: &App) -> Div {
	let theme = cx.theme();
	let sketch = [110., 140., 84.].map(|width| {
		div()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(26.))
			.child(
				div()
					.flex_none()
					.size(px(16.))
					.rounded_full()
					.shadow(edge(theme.line_3)),
			)
			.child(bar(width, theme.line_1))
	});
	column()
		.child(div().w(px(180.)).flex().flex_col().children(sketch))
		.child(title(text::written_at_the_end(cx)))
}

/// Of the parts that are not built yet: they only have their drawing.
#[cfg(feature = "sample")]
pub mod drawn {
	use astreo_ui::{ButtonKind, IconName, button, icon};

	use super::*;
	use crate::text::terminal::drawn as text;

	pub fn preview(cx: &App) -> Div {
		let theme = cx.theme();
		let dots = [(); 3].map(|()| div().size(px(6.)).rounded_full().bg(theme.line_2));
		let window = div()
			.flex()
			.flex_col()
			.w(px(190.))
			.h(px(112.))
			.rounded(px(10.))
			.shadow(edge(theme.line_2))
			.child(
				div()
					.flex()
					.gap(px(5.))
					.px(px(10.))
					.py(px(9.))
					.border_b(px(1.5))
					.border_color(theme.line_2)
					.children(dots),
			)
			.child(
				div()
					.flex_1()
					.pt(px(0.5))
					.flex()
					.items_center()
					.justify_center()
					.child(icon(IconName::Globe).size(24.).color(theme.text_3)),
			);
		column()
			.child(window)
			.child(title(text::web_is_off(cx)))
			.child(
				div().mt(px(16.)).child(
					button("turn-on", text::turn_on(cx))
						.kind(ButtonKind::Main)
						.height(32.),
				),
			)
	}
}
