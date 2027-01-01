//! The colours of Astreo, dark and light.
//!
//! Views ask for the theme with [`ActiveTheme::theme`] and never write a colour of their own.

use std::sync::LazyLock;

use gpui::{App, BoxShadow, Global, Hsla, Rgba, Window, WindowAppearance, px};

/// Every colour a screen may use.
#[derive(Clone)]
pub struct Theme {
	pub is_dark: bool,
	/// Behind everything.
	pub page: Hsla,
	/// A pane that holds content.
	pub pane: Hsla,
	/// A box inside a pane.
	pub card: Hsla,
	pub raised: Hsla,
	/// What floats over the rest: the composer, menus, names of icons.
	pub float: Hsla,
	/// What the person wrote.
	pub bubble: Hsla,
	/// Faint fill, from a hint to a pressed button.
	pub fill_1: Hsla,
	pub fill_2: Hsla,
	pub fill_3: Hsla,
	/// Lines, from the faintest.
	pub line_1: Hsla,
	pub line_2: Hsla,
	pub line_3: Hsla,
	/// Text, from the strongest.
	pub text_1: Hsla,
	pub text_2: Hsla,
	pub text_3: Hsla,
	/// Line numbers.
	pub number: Hsla,
	/// Astreo's lavender: as a mark, as text, as the fill of the main button and as a tint.
	pub accent: Hsla,
	pub accent_ink: Hsla,
	pub accent_fill: Hsla,
	pub accent_soft: Hsla,
	/// Around the pane in use.
	pub focus_ring: Hsla,
	/// Something at work.
	pub live: Hsla,
	/// Good: as a mark, as text, as a tint; then under an added line, its gutter and its changed words.
	pub ok: Hsla,
	pub ok_ink: Hsla,
	pub ok_soft: Hsla,
	pub ok_line: Hsla,
	pub ok_gutter: Hsla,
	pub ok_word: Hsla,
	/// The same for what is wrong or removed.
	pub bad: Hsla,
	pub bad_ink: Hsla,
	pub bad_soft: Hsla,
	pub bad_line: Hsla,
	pub bad_gutter: Hsla,
	pub bad_word: Hsla,
	/// It is the person's turn.
	pub warn: Hsla,
	pub warn_ink: Hsla,
	pub warn_soft: Hsla,
	pub warn_ground: Hsla,
	/// The line of code a note is about, and the note under it.
	pub lit: Hsla,
	pub lit_note: Hsla,
	/// A printed sheet and its ink.
	pub paper: Hsla,
	pub ink: Hsla,
	/// The glass of the bots, and their eyes out of the liquid.
	pub glass: Hsla,
	pub eye: Hsla,
	/// Claude's mark.
	pub clay: Hsla,
	/// What each agent spent, in the charts.
	pub claude: Hsla,
	pub codex: Hsla,
	pub syntax: Syntax,
	/// The edge and the shadow of what floats.
	pub shadow: [BoxShadow; 2],
}

/// The colours of code.
#[derive(Clone)]
pub struct Syntax {
	pub text: Hsla,
	pub attribute: Hsla,
	pub punctuation: Hsla,
	pub comment: Hsla,
	pub keyword: Hsla,
	pub function: Hsla,
	pub type_: Hsla,
	pub string: Hsla,
	pub number: Hsla,
}

static DARK: LazyLock<Theme> = LazyLock::new(|| Theme {
	is_dark: true,
	page: hex(0x09090b),
	pane: hex(0x0f0f12),
	card: hex(0x17171a),
	raised: hex(0x1d1d20),
	float: hex(0x232326),
	bubble: hex(0x242427),
	fill_1: mix(0xffffff, 0.04),
	fill_2: mix(0xffffff, 0.07),
	fill_3: mix(0xffffff, 0.11),
	line_1: mix(0xffffff, 0.07),
	line_2: mix(0xffffff, 0.11),
	line_3: mix(0xffffff, 0.17),
	text_1: hex(0xededed),
	text_2: hex(0xa1a1a1),
	text_3: hex(0x8a8a92),
	number: hex(0x7e7e87),
	accent: hex(0xa594ff),
	accent_ink: hex(0xc6bcff),
	accent_fill: hex(0x6a5ae6),
	accent_soft: mix(0xa594ff, 0.14),
	focus_ring: mix(0xa594ff, 0.42),
	live: hex(0xd4d4da),
	ok: hex(0x3ecf8e),
	ok_ink: hex(0x3ecf8e),
	ok_soft: mix(0x3ecf8e, 0.12),
	ok_line: mix(0x2eb46e, 0.1),
	ok_gutter: mix(0x2eb46e, 0.15),
	ok_word: mix(0x2ebe73, 0.36),
	bad: hex(0xff6166),
	bad_ink: hex(0xff7b7f),
	bad_soft: mix(0xff6166, 0.12),
	bad_line: mix(0xf85156, 0.09),
	bad_gutter: mix(0xf85156, 0.14),
	bad_word: mix(0xf85156, 0.36),
	warn: hex(0xf5a524),
	warn_ink: hex(0xf5a524),
	warn_soft: mix(0xf5a524, 0.13),
	warn_ground: mix(0xf5a524, 0.085),
	lit: mix(0xa594ff, 0.19),
	lit_note: mix(0xa594ff, 0.09),
	paper: hex(0xe9e9ec),
	ink: hex(0x9a9aa3),
	glass: hex(0x0d0d10),
	eye: hex(0xffffff),
	clay: hex(0xe08a68),
	claude: hex(0xd97757),
	codex: hex(0x5a8cff),
	syntax: Syntax {
		text: hex(0xdcdfe6),
		attribute: hex(0xdcdfe6),
		punctuation: hex(0xb3b6c0),
		comment: hex(0x7f828c),
		keyword: hex(0x41c4fc),
		function: hex(0x41faa6),
		type_: hex(0x41c4fc),
		string: hex(0xdfc88f),
		number: hex(0xfac06d),
	},
	shadow: [
		shadow(0.0, 0.0, 1.0, mix(0xffffff, 0.08)),
		shadow(12.0, 32.0, 0.0, mix(0x000000, 0.5)),
	],
});

static LIGHT: LazyLock<Theme> = LazyLock::new(|| Theme {
	is_dark: false,
	page: hex(0xe9e9e6),
	pane: hex(0xfbfbfa),
	card: hex(0xf3f3f1),
	raised: hex(0xf0f0ef),
	float: hex(0xffffff),
	bubble: hex(0xe6e6e3),
	fill_1: mix(0x1b1c20, 0.03),
	fill_2: mix(0x1b1c20, 0.06),
	fill_3: mix(0x1b1c20, 0.1),
	line_1: mix(0x1b1c20, 0.08),
	line_2: mix(0x1b1c20, 0.12),
	line_3: mix(0x1b1c20, 0.18),
	text_1: hex(0x1b1c20),
	text_2: hex(0x55575f),
	text_3: hex(0x666870),
	number: hex(0x70727a),
	accent: hex(0x6a5ae6),
	accent_ink: hex(0x4a3bbd),
	accent_fill: hex(0x6a5ae6),
	accent_soft: mix(0x6a5ae6, 0.11),
	focus_ring: mix(0x6a5ae6, 0.45),
	live: hex(0x55575f),
	ok: hex(0x2fae74),
	ok_ink: hex(0x15784b),
	ok_soft: mix(0x2fae74, 0.12),
	ok_line: mix(0x2fae74, 0.09),
	ok_gutter: mix(0x2fae74, 0.18),
	ok_word: mix(0x2fae74, 0.3),
	bad: hex(0xe5484d),
	bad_ink: hex(0xc4262e),
	bad_soft: mix(0xe5484d, 0.1),
	bad_line: mix(0xe5484d, 0.07),
	bad_gutter: mix(0xe5484d, 0.14),
	bad_word: mix(0xe5484d, 0.24),
	warn: hex(0xd98a0b),
	warn_ink: hex(0x8f5300),
	warn_soft: mix(0xd98a0b, 0.14),
	warn_ground: mix(0xd98a0b, 0.1),
	lit: mix(0x6a5ae6, 0.15),
	lit_note: mix(0x6a5ae6, 0.07),
	paper: hex(0xffffff),
	ink: hex(0xa9abb2),
	glass: hex(0xffffff),
	eye: hex(0x0b0914),
	clay: hex(0xc05f3c),
	claude: hex(0xc05f3c),
	codex: hex(0x3d6fff),
	syntax: Syntax {
		text: hex(0x26272c),
		attribute: hex(0x26272c),
		punctuation: hex(0x55575f),
		comment: hex(0x70727a),
		keyword: hex(0x6b35a3),
		function: hex(0x213c96),
		type_: hex(0x0f5e74),
		string: hex(0x1d6947),
		number: hex(0x914f07),
	},
	shadow: [
		shadow(0.0, 0.0, 1.0, mix(0x1b1c20, 0.09)),
		shadow(10.0, 28.0, 0.0, mix(0x1b1c20, 0.12)),
	],
});

/// The same over a picture, where greys have to be stronger to be read and lines to be seen. The
/// pane in use loses its lavender: the picture brings the colour.
static DARK_OVER: LazyLock<Theme> = LazyLock::new(|| Theme {
	card: hex(0x18181b),
	float: hex(0x2a2a2d),
	bubble: mix(0xffffff, 0.105),
	fill_1: mix(0xffffff, 0.055),
	fill_2: mix(0xffffff, 0.09),
	fill_3: mix(0xffffff, 0.145),
	line_1: mix(0xffffff, 0.1),
	line_2: mix(0xffffff, 0.14),
	line_3: mix(0xffffff, 0.3),
	text_1: hex(0xf3f3f4),
	text_2: hex(0xcdcdd2),
	text_3: hex(0xb9b9c1),
	number: hex(0xb2b2ba),
	focus_ring: mix(0xffffff, 0.16),
	ok_ink: hex(0x4fdb9e),
	bad_ink: hex(0xff8d90),
	warn_ink: hex(0xfbbb5b),
	syntax: Syntax {
		attribute: hex(0x6fd0ff),
		punctuation: hex(0xc8cbd3),
		comment: hex(0xa9acb5),
		keyword: hex(0x5ccbff),
		type_: hex(0x6fd0ff),
		..DARK.syntax.clone()
	},
	shadow: [
		shadow(0.0, 0.0, 1.0, mix(0xffffff, 0.11)),
		shadow(12.0, 32.0, 0.0, mix(0x000000, 0.45)),
	],
	..DARK.clone()
});

static LIGHT_OVER: LazyLock<Theme> = LazyLock::new(|| Theme {
	fill_1: mix(0x1b1c20, 0.05),
	fill_2: mix(0x1b1c20, 0.08),
	fill_3: mix(0x1b1c20, 0.13),
	line_1: mix(0x1b1c20, 0.11),
	line_2: mix(0x1b1c20, 0.15),
	line_3: mix(0x1b1c20, 0.28),
	text_2: hex(0x3f4148),
	text_3: hex(0x4b4d54),
	number: hex(0x5b5d65),
	focus_ring: mix(0x1b1c20, 0.2),
	ok_ink: hex(0x0f5f3a),
	bad_ink: hex(0xa31d25),
	warn_ink: hex(0x744300),
	syntax: Syntax {
		punctuation: hex(0x4b4d54),
		comment: hex(0x5b5d65),
		string: hex(0x185a3c),
		..LIGHT.syntax.clone()
	},
	..LIGHT.clone()
});

/// How the person wants the app: like the system, or always one of the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
	#[default]
	System,
	Dark,
	Light,
}

struct Current {
	theme: &'static Theme,
	appearance: Appearance,
	over_picture: bool,
}

impl Global for Current {}

/// The theme in use, from any context.
pub trait ActiveTheme {
	fn theme(&self) -> &'static Theme;
}

impl ActiveTheme for App {
	fn theme(&self) -> &'static Theme {
		self.try_global::<Current>()
			.map_or(&DARK, |current| current.theme)
	}
}

impl Theme {
	pub fn dark() -> &'static Self {
		&DARK
	}

	pub fn light() -> &'static Self {
		&LIGHT
	}

	/// The colours that are read over a picture.
	pub fn over_picture(dark: bool) -> &'static Self {
		if dark { &DARK_OVER } else { &LIGHT_OVER }
	}
}

/// Chooses how the app looks and repaints every window.
pub fn set_appearance(appearance: Appearance, window: &Window, cx: &mut App) {
	apply(appearance, window.appearance(), cx);
}

/// Follows the system's change between dark and light, unless the person chose one.
pub fn system_appearance_changed(window: &Window, cx: &mut App) {
	let appearance = cx
		.try_global::<Current>()
		.map_or(Appearance::System, |current| current.appearance);
	apply(appearance, window.appearance(), cx);
}

/// Changes to the colours that are read over a picture, or back.
pub fn set_over_picture(over_picture: bool, cx: &mut App) {
	let (dark, appearance, before) =
		cx.try_global::<Current>()
			.map_or((true, Appearance::System, false), |current| {
				(
					current.theme.is_dark,
					current.appearance,
					current.over_picture,
				)
			});
	if over_picture != before {
		cx.set_global(Current {
			theme: theme(dark, over_picture),
			appearance,
			over_picture,
		});
		cx.refresh_windows();
	}
}

fn theme(dark: bool, over_picture: bool) -> &'static Theme {
	match (dark, over_picture) {
		(true, false) => Theme::dark(),
		(false, false) => Theme::light(),
		(dark, true) => Theme::over_picture(dark),
	}
}

fn apply(appearance: Appearance, system: WindowAppearance, cx: &mut App) {
	let over_picture = cx
		.try_global::<Current>()
		.is_some_and(|current| current.over_picture);
	let dark = match appearance {
		Appearance::System => matches!(
			system,
			WindowAppearance::Dark | WindowAppearance::VibrantDark
		),
		Appearance::Dark => true,
		Appearance::Light => false,
	};
	cx.set_global(Current {
		theme: theme(dark, over_picture),
		appearance,
		over_picture,
	});
	cx.refresh_windows();
}

fn hex(rgb: u32) -> Hsla {
	mix(rgb, 1.)
}

/// An opaque colour seen at `alpha`.
fn mix(rgb: u32, alpha: f32) -> Hsla {
	let channel = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.;
	Rgba {
		r: channel(16),
		g: channel(8),
		b: channel(0),
		a: alpha,
	}
	.into()
}

/// With the blur of CSS, which is twice the one of GPUI.
fn shadow(y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
	BoxShadow::new(px(0.), px(y), color)
		.blur_radius(px(blur / 2.))
		.spread_radius(px(spread))
}
