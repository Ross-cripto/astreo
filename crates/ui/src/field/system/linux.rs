use std::time::Duration;

use gpui::{App, KeyBinding};

use super::super::actions::{
	Cancel, Copy, Cut, Enter, Erase, Motion::*, Move, Newline, Paste, Redo, Select, SelectAll,
	Send, Tab, Undo,
};

pub const BLINK: Duration = Duration::from_millis(600);
/// GTK leaves the caret on after ten seconds without typing.
pub const BLINKS: Option<usize> = Some(16);
pub const LEAVES_BY_THE_EDGES: bool = false;
pub const SELECTIONS_ONLY_GROW: bool = false;

pub fn bindings(context: &'static str) -> Vec<KeyBinding> {
	macro_rules! keys {
		($($keys:literal => $action:expr,)*) => {
			vec![$(KeyBinding::new($keys, $action, Some(context))),*]
		};
	}
	keys! {
		"left" => Move(Left),
		"right" => Move(Right),
		"up" => Move(Up),
		"down" => Move(Down),
		"ctrl-left" => Move(WordLeft),
		"ctrl-right" => Move(WordRight),
		"ctrl-up" => Move(LineAbove),
		"ctrl-down" => Move(LineBelow),
		"home" => Move(RowStart),
		"end" => Move(RowEnd),
		"ctrl-home" => Move(TextStart),
		"ctrl-end" => Move(TextEnd),
		"pageup" => Move(PageUp),
		"pagedown" => Move(PageDown),

		"shift-left" => Select(Left),
		"shift-right" => Select(Right),
		"shift-up" => Select(Up),
		"shift-down" => Select(Down),
		"ctrl-shift-left" => Select(WordLeft),
		"ctrl-shift-right" => Select(WordRight),
		"ctrl-shift-up" => Select(LineAbove),
		"ctrl-shift-down" => Select(LineBelow),
		"shift-home" => Select(RowStart),
		"shift-end" => Select(RowEnd),
		"ctrl-shift-home" => Select(TextStart),
		"ctrl-shift-end" => Select(TextEnd),
		"shift-pageup" => Select(PageUp),
		"shift-pagedown" => Select(PageDown),
		"ctrl-a" => SelectAll,

		"backspace" => Erase(Left),
		"shift-backspace" => Erase(Left),
		"delete" => Erase(Right),
		"ctrl-backspace" => Erase(WordLeft),
		"ctrl-delete" => Erase(WordRight),
		"ctrl-shift-backspace" => Erase(RowStart),
		"ctrl-shift-delete" => Erase(RowEnd),

		"ctrl-z" => Undo,
		"ctrl-shift-z" => Redo,
		"ctrl-y" => Redo,
		"ctrl-x" => Cut,
		"shift-delete" => Cut,
		"ctrl-c" => Copy,
		"ctrl-insert" => Copy,
		"ctrl-v" => Paste,
		"ctrl-shift-v" => Paste,
		"shift-insert" => Paste,

		"enter" => Enter,
		"shift-enter" => Newline,
		"ctrl-enter" => Send,
		"escape" => Cancel,
		"tab" => Tab,
	}
}

/// What is selected can be pasted with the middle button, here and in any other app.
pub fn keep_selected(text: impl FnOnce() -> String, cx: &App) {
	cx.write_to_primary(gpui::ClipboardItem::new_string(text()));
}

pub fn selected_elsewhere(cx: &App) -> Option<String> {
	cx.read_from_primary()?.text()
}

/// There is no dictation every desktop has.
pub fn can_dictate() -> bool {
	false
}
pub fn dictate() {}
