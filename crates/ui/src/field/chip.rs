use gpui::{AnyElement, App, FontWeight, Pixels, div, prelude::*, px};

use super::{content::Mention, shape::Shaper};
use crate::{ActiveTheme, TextExt};

pub(super) const CHIP_HEIGHT: Pixels = px(22.);
pub(super) const CHIP_MARGIN: Pixels = px(1.);
const GAP: Pixels = px(5.);
const RIGHT: Pixels = px(7.);
const TEXT_SIZE: Pixels = px(13.);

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
	let mark = mention.mark.as_ref().map_or(px(0.), |mark| mark.size + GAP);
	let detail = mention.detail.as_ref().map_or(px(0.), |detail| {
		GAP + shaper.width_of(detail, TEXT_SIZE, FontWeight::NORMAL)
	});
	let label = shaper.width_of(&mention.label, TEXT_SIZE, FontWeight::MEDIUM);
	CHIP_MARGIN * 2. + left_of(mention) + mark + label + detail + RIGHT
}

/// `is_cut` when the mention is wider than the room there is for it.
pub(super) fn chip(
	mention: &Mention,
	width: Pixels,
	is_cut: bool,
	is_dimmed: bool,
	cx: &App,
) -> AnyElement {
	let theme = cx.theme();
	div()
		.flex()
		.items_center()
		.gap(GAP)
		.h(CHIP_HEIGHT)
		.w(width)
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
		.into_any_element()
}
