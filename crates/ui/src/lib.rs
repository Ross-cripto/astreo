//! Astreo's design system.
//!
//! Everything a screen is made of: colours, type, icons, bots and controls. It knows nothing about
//! projects, tasks or agents, so a screen gives it plain values.

mod assets;
mod bot;
mod button;
mod code;
mod composer;
mod controls;
mod field;
mod hint;
mod icon;
mod shape;
mod sheen;
mod text;
mod theme;

pub use assets::{AgentMark, Assets, IconName, TileName};
pub use bot::{Bot, BotColor, BotMood, BotShape, bot};
pub use button::{Button, ButtonKind, IconButton, button, icon_button};
pub use code::{CodeLine, LineChange, Token, code_line, code_text, inline_code};
pub use composer::{Composer, composer, pill};
pub use controls::{
	Tone, badge, chip, counts, dot, file_path, kbd, progress_dashes, row_label, segmented, tick,
};
pub use field::{
	Field, FieldEvent, Mention, MenuKey, Piece, Query, actions as field_actions, field_area,
};
pub use hint::{Hint, HintAlign, HintSide, hint};
pub use icon::{Icon, Tile, TileLook, agent_mark, done_ring, icon, tile};
pub use shape::{card, float, pane};
pub use sheen::{Sheen, sheen};
pub use text::{MONO, SANS, TextExt, rich};
pub use theme::{ActiveTheme, Appearance, Theme, set_appearance, system_appearance_changed};

use gpui::App;

/// Loads the fonts and binds the keys of the fields. Call it once, before the first window.
pub fn init(cx: &mut App) {
	let fonts = assets::FONTS.map(std::borrow::Cow::Borrowed).to_vec();
	cx.text_system()
		.add_fonts(fonts)
		.expect("the bundled fonts are valid");
	field::actions::bind_keys(cx);
}
