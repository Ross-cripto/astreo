use gpui::{
	AnyElement, App, Div, FontWeight, Pixels, Point, Size, Window, div, point, prelude::*, px, size,
};

use super::{content::Mention, shape::Shaper};
use crate::{ActiveTheme, TextExt};

const CHIP_HEIGHT: Pixels = px(22.);
const CHIP_MARGIN: Pixels = px(1.);
const GAP: Pixels = px(5.);
const RIGHT: Pixels = px(7.);
const TEXT_SIZE: Pixels = px(13.);

/// Its box grows with the text, and with a smaller one it still has room for what is before it.
pub(super) fn chip_height(text_scale: f32) -> Pixels {
	CHIP_HEIGHT * text_scale.max(1.)
}

fn left_of(mention: &Mention) -> Pixels {
	match &mention.mark {
		// A bot is drawn to its edges, and an icon isn't.
		Some(mark) if mark.size >= px(15.) => px(5.),
		Some(_) => px(6.),
		None => RIGHT,
	}
}

/// The room a mention takes in its row, with what separates it from the text.
pub(super) fn chip_width(mention: &Mention, shaper: &Shaper) -> Pixels {
	let text_size = TEXT_SIZE * shaper.text_scale;
	let mark = mention.mark.as_ref().map_or(px(0.), |mark| mark.size + GAP);
	let detail = mention.detail.as_ref().map_or(px(0.), |detail| {
		GAP + shaper.width_of(detail, text_size, FontWeight::NORMAL)
	});
	let label = shaper.width_of(&mention.label, text_size, FontWeight::MEDIUM);
	CHIP_MARGIN * 2. + left_of(mention) + mark + label + detail + RIGHT
}

/// Puts a mention in its place, from the left of what is being prepainted. `width` is the room there
/// is for it, and it is cut when it needs more.
pub(super) fn prepaint_chip(
	mention: &Mention,
	origin: Point<Pixels>,
	width: Pixels,
	is_dimmed: bool,
	shaper: &Shaper,
	window: &mut Window,
	cx: &mut App,
) -> AnyElement {
	let is_cut = chip_width(mention, shaper) > width + px(0.5);
	let width = width - CHIP_MARGIN * 2.;
	let box_size = size(width, chip_height(shaper.text_scale));
	let mut chip = chip(mention, box_size, is_cut, is_dimmed, cx).into_any_element();
	let room = box_size.map(Into::into);
	chip.prepaint_as_root(origin + point(CHIP_MARGIN, px(0.)), room, window, cx);
	chip
}

fn chip(mention: &Mention, box_size: Size<Pixels>, is_cut: bool, is_dimmed: bool, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.items_center()
		.gap(GAP)
		.h(box_size.height)
		.w(box_size.width)
		.pl(left_of(mention))
		.pr(RIGHT)
		.rounded(px(6.))
		.bg(theme.fill_3)
		// One less than the box, to be half a pixel lower as in the drawings.
		.type_size(13., 21.)
		.weight(500.)
		.text_color(if is_dimmed {
			theme.text_3
		} else {
			theme.text_1
		})
		.whitespace_nowrap()
		.children(mention.mark.as_ref().map(|mark| {
			div()
				.flex_none()
				.size(mark.size)
				.flex()
				.items_center()
				.justify_center()
				.child((mark.render)(cx))
		}))
		.child(
			div()
				.when(is_cut, |label| label.min_w_0().truncate())
				.child(mention.label.clone()),
		)
		.children(
			mention
				.detail
				.clone()
				.map(|detail| div().weight(400.).text_color(theme.text_2).child(detail)),
		)
}
