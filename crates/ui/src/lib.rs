//! Astreo's design system.
//!
//! Everything a screen is made of: colours, type, icons, bots and controls. It knows nothing about
//! projects, tasks or agents, so a screen gives it plain values.

mod assets;
mod backdrop;
mod bar_chart;
mod bot;
mod button;
mod code;
mod code_look;
mod code_view;
mod composer;
mod controls;
mod cursor;
mod field;
mod form;
mod hint;
mod icon;
mod live_bot;
mod markdown;
mod marked;
mod menu;
mod motion;
mod search_field;
mod shape;
mod share_bar;
mod sheen;
mod spell;
mod spot;
mod terminal;
mod text;
mod theme;

pub use assets::{AgentMark, Assets, IconName, ServiceMark, TileName};
pub use backdrop::{Backdrop, Faint, set_backdrop};
pub use bar_chart::{BarChart, ChartBar, bar_chart, chart_step};
pub use bot::{Bot, BotColor, BotMood, BotShape, bot, bot_picture};
pub use button::{Button, ButtonKind, IconButton, button, focus, icon_button};
pub use code::{
	CodeLine, LineChange, Token, code_height, code_letter, code_line, code_text, inline_code, note,
};
pub use code_look::{code_family, set_code_look};
pub use code_view::{BarKind, CODE, CodeRow, CodeShape, CodeView, CodeViewEvent, code_keys};
pub use composer::{Composer, composer, pill};
pub use controls::{
	Tone, badge, chip, counts, dot, file_path, kbd, progress_dashes, row_label, segmented, tick,
};
pub use cursor::Cursor;
pub use field::{
	Field, FieldEvent, Mention, MentionText, MenuKey, Piece as FieldPiece, Query,
	actions as field_actions, can_dictate, field_area, mention_text, set_enter_sends,
};
pub use form::{
	FormBox, LevelBars, Section, Stepper, Switch, checkbox, choice, form_box, form_row,
	form_row_with, keycap, level_bars, meter, section, select, select_face, stepper, switch,
};
pub use hint::{Hint, HintAlign, HintSide, ShownHint, hint};
pub use icon::{
	Arrow, Icon, Tile, TileLook, agent_mark, arrow, done_ring, icon, person_face, service_mark,
	tile,
};
pub use live_bot::{BotMotion, BotPlace, FULL, HALF, LITTLE, LiveBot, launch, swell};
pub use markdown::{CodeBlock, MARKDOWN, Markdown, MarkdownEvent, markdown_keys, web_link};
pub use marked::{Marked, marked};
pub use menu::{Menu, MenuHandle, MenuItem, menu, menu_item};
pub use motion::curve;
pub use search_field::{SearchField, Searched};
pub use shape::{card, dashes, edge, float, pane, ring};
pub use share_bar::{legend, share_bar};
pub use sheen::{Sheen, sheen};
pub use spell::code_columns;
pub use spot::{Spot, seek, sought, spot, take_sought};
pub use terminal::{
	TermColor, TermCursor, TermCursorShape, TermLink, TermMouseAction, TermRun, TermSelectBy,
	TermSelection, TerminalInput, TerminalPicture, TerminalView,
};
pub use text::{MONO, Piece, Rich, SANS, TextExt, piece, rich, set_text_size};
pub use theme::{
	ActiveTheme, Appearance, Theme, set_appearance, set_over_picture, system_appearance_changed,
};

use gpui::App;

/// Loads the fonts and binds the keys of the pieces. Call it once, before the first window.
pub fn init(cx: &mut App) {
	let fonts = assets::FONTS.map(std::borrow::Cow::Borrowed).to_vec();
	cx.text_system()
		.add_fonts(fonts)
		.expect("the bundled fonts are valid");
	bind_keys(cx);
}

/// Binds the keys of the fields and the menus, again after the app clears every key.
pub fn bind_keys(cx: &mut App) {
	field::actions::bind_keys(cx);
	menu::bind_keys(cx);
}
