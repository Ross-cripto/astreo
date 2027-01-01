//! The font and the size of code, which the person chooses for the whole app.

use std::sync::{PoisonError, RwLock};

use gpui::{App, Font, Pixels, SharedString, font, px};

use crate::MONO;

/// The size of code as it is drawn.
const DRAWN: f32 = 12.5;

/// It is not a global of GPUI because a style is written without the app at hand.
static LOOK: RwLock<Look> = RwLock::new(Look {
	family: SharedString::new_static(MONO),
	size: DRAWN,
});

#[derive(Clone, PartialEq)]
struct Look {
	family: SharedString,
	size: f32,
}

fn look() -> Look {
	LOOK.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Writes the code of every window in this font, or in the one of the app, and at this size.
pub fn set_code_look(family: Option<&str>, size: f32, cx: &mut App) {
	let chosen = Look {
		family: family.map_or(SharedString::new_static(MONO), |name| {
			SharedString::from(name.to_owned())
		}),
		size,
	};
	if look() != chosen {
		*LOOK.write().unwrap_or_else(PoisonError::into_inner) = chosen;
		cx.refresh_windows();
	}
}

pub fn code_family() -> SharedString {
	look().family
}

pub(crate) fn code_font() -> Font {
	font(code_family())
}

/// How many times bigger than drawn code is.
pub(crate) fn code_scale() -> f32 {
	look().size / DRAWN
}

pub(crate) fn code_size() -> Pixels {
	px(look().size)
}
