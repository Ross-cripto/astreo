//! What a guardrail holds to, drawn with the project's own colours, letter and screen.

use astreo_engine::limits::{Show, Swatch};
use astreo_ui::{ActiveTheme, IconName, MONO, TextExt, icon};
use gpui::{
	AnyElement, App, BoxShadow, Div, Font, FontFallbacks, SharedString, div, font,
	linear_color_stop, linear_gradient, prelude::*, px, rgb, white,
};

use super::pieces::edge;

/// The page of the drawings: a web of the person's and not a part of Astreo, so it is the same in
/// dark and in light.
mod page {
	pub const PAPER: u32 = 0xf7f4ee;
	pub const INK: u32 = 0x2b2a27;
	pub const LINE: u32 = 0xd8d2c4;
	pub const GREEN: u32 = 0x2f7a4a;
	pub const PHONE: u32 = 0x2c2c31;
	pub const TILES: [(u32, u32); 2] = [(0xd9a066, 0xa65f3a), (0x7da58c, GREEN)];
}

/// A font that may not be in this computer, with others that look like it.
pub fn serif(name: &str) -> Font {
	let close = ["Georgia", "Times New Roman", "DejaVu Serif", "Noto Serif"];
	Font {
		fallbacks: Some(FontFallbacks::from_fonts(close.map(str::to_owned).to_vec())),
		..font(SharedString::from(name.to_owned()))
	}
}

pub fn drawing(show: &Show, cx: &App) -> AnyElement {
	match show {
		Show::Colors(swatches) => colors(swatches, cx).into_any_element(),
		Show::Letter { font, sizes } => letter(font, sizes, cx).into_any_element(),
		Show::Width { pixels, title } => width(*pixels, title, cx).into_any_element(),
		Show::Keyboard { field, button } => keyboard(field, button, cx).into_any_element(),
	}
}

fn measure(text: String, cx: &App) -> Div {
	div()
		.font_family(MONO)
		.type_size(12., 16.)
		.text_color(cx.theme().text_3)
		.child(text)
}

fn colors(swatches: &[Swatch], cx: &App) -> Div {
	const IN_A_ROW: usize = 6;
	let line = cx.theme().line_2;
	let places = swatches.len().min(IN_A_ROW);
	div()
		.flex()
		.flex_col()
		.gap(px(12.))
		.children(swatches.chunks(IN_A_ROW).map(|row| {
			let empty = (row.len()..places).map(|_| div().flex_1());
			div()
				.flex()
				.gap(px(8.))
				.children(row.iter().map(|swatch| {
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.h(px(52.))
								.rounded(px(9.))
								.bg(rgb(swatch.color))
								.shadow(edge(line, 1.)),
						)
						.child(
							div()
								.mt(px(7.))
								.type_size(13., 17.)
								.truncate()
								.child(swatch.name.clone()),
						)
						.child(measure(format!("#{:06x}", swatch.color), cx).line_height(px(17.)))
				}))
				.children(empty)
		}))
}

fn letter(name: &str, sizes: &[u16], cx: &App) -> Div {
	div()
		.flex()
		.flex_wrap()
		.items_end()
		.gap_x(px(30.))
		.gap_y(px(12.))
		.children(sizes.iter().map(|size| {
			let size = f32::from(*size);
			div()
				.child(
					div()
						.font(serif(name))
						.type_size(size, (size * 1.25).max(30.))
						.whitespace_nowrap()
						.child(name.to_owned()),
				)
				.child(measure(format!("{size} px"), cx).mt(px(3.)))
		}))
}

/// A phone as wide as the guardrail says, cut by the bottom of its card.
fn width(pixels: u16, title: &str, cx: &App) -> Div {
	let theme = cx.theme();
	let end = || {
		div()
			.absolute()
			.top_0()
			.w(px(1.))
			.h(px(9.))
			.bg(theme.text_3)
	};
	let ruler = div()
		.relative()
		.flex()
		.justify_center()
		.items_center()
		.w(px(196.))
		.h(px(9.))
		.mb(px(9.))
		.child(end().left_0())
		.child(end().right_0())
		.child(
			div()
				.absolute()
				.left_0()
				.right_0()
				.top(px(4.))
				.h(px(1.))
				.bg(theme.text_3),
		)
		.child(
			measure(format!("{pixels} px"), cx)
				.relative()
				.px(px(8.))
				.bg(theme.card)
				.text_color(theme.text_1),
		);
	let tiles = page::TILES.map(|(top, bottom)| {
		div()
			.flex_1()
			.h(px(60.))
			.rounded_t(px(7.))
			.bg(linear_gradient(
				180.,
				linear_color_stop(rgb(top), 0.),
				linear_color_stop(rgb(bottom), 1.),
			))
	});
	let screen = div()
		.size_full()
		.pt(px(13.))
		.px(px(12.))
		.rounded_t(px(18.))
		.bg(rgb(page::PAPER))
		.text_color(rgb(page::INK))
		.child(
			div()
				.mb(px(9.))
				.font(serif("Georgia"))
				.type_size(15., 18.)
				.weight(600.)
				.truncate()
				.child(title.to_owned()),
		)
		.child(div().flex().gap(px(8.)).children(tiles));
	div()
		.flex()
		.flex_col()
		.items_center()
		.mb(px(-14.))
		.child(ruler)
		.child(
			div()
				.w(px(208.))
				.h(px(92.))
				.pt(px(6.))
				.px(px(6.))
				.rounded_t(px(24.))
				.bg(rgb(page::PHONE))
				.overflow_hidden()
				.child(screen),
		)
}

fn keyboard(field: &str, button: &str, cx: &App) -> Div {
	let theme = cx.theme();
	let key = || {
		div()
			.flex_none()
			.flex()
			.items_center()
			.justify_center()
			.h(px(28.))
			.px(px(9.))
			.rounded(px(7.))
			.bg(theme.raised)
			.shadow(vec![
				BoxShadow::new(px(0.), px(0.), theme.line_2)
					.spread_radius(px(1.))
					.inset(),
				BoxShadow::new(px(0.), px(-2.), theme.line_2).inset(),
			])
			.type_size(12., 16.)
			.weight(500.)
	};
	let button = div()
		.flex_none()
		.flex()
		.items_center()
		.h(px(34.))
		.px(px(14.))
		.rounded(px(7.))
		.bg(rgb(page::GREEN))
		.text_color(white())
		// The ring that says where the keyboard is, with the page between it and the button.
		.shadow(vec![
			BoxShadow::new(px(0.), px(0.), rgb(page::INK).into()).spread_radius(px(4.)),
			BoxShadow::new(px(0.), px(0.), rgb(page::PAPER).into()).spread_radius(px(2.)),
		])
		.child(button.to_owned());
	let panel = div()
		.flex_1()
		.min_w_0()
		.flex()
		.items_center()
		.gap(px(11.))
		.h(px(62.))
		.ml(px(11.))
		.pl(px(14.))
		.pr(px(16.))
		.rounded(px(9.))
		.bg(rgb(page::PAPER))
		.text_color(rgb(page::INK))
		.font(serif("Georgia"))
		.text_size(px(13.))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.flex()
				.items_center()
				.h(px(34.))
				.pl(px(11.))
				.rounded(px(7.))
				.border_1()
				.border_color(rgb(page::LINE))
				.bg(white())
				.child(div().truncate().child(field.to_owned())),
		)
		.child(button);
	div()
		.flex()
		.items_center()
		.gap(px(7.))
		.child(key().min_w(px(42.)).child("Tab"))
		.child(key().min_w(px(34.)).child(icon(IconName::Enter).size(13.)))
		.child(panel)
}
