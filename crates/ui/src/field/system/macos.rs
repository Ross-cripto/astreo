use std::time::Duration;

use gpui::{App, KeyBinding};
use objc2::{
	msg_send,
	runtime::{AnyClass, AnyObject},
	sel,
};

use super::super::actions::{
	Cancel, Copy, Cut, Enter, Erase, Motion::*, Move, Newline, OpenLine, Paste, Redo, Scroll,
	ScrollTo, Select, SelectAll, Send, ShowCharacters, Tab, Transpose, Undo, Yank,
};

pub const BLINK: Duration = Duration::from_millis(500);
/// The caret never stops blinking by itself.
pub const BLINKS: Option<usize> = None;
/// Up in the first row goes to the start of the text, and down in the last one to its end.
pub const LEAVES_BY_THE_EDGES: bool = true;
/// Selecting up to the start or the end of something never gives up what was selected, and a
/// selection made with the mouse grows from the end the arrow points to.
pub const SELECTIONS_ONLY_GROW: bool = true;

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
		"alt-left" => Move(WordLeft),
		"alt-right" => Move(WordRight),
		"alt-up" => Move(LineAbove),
		"alt-down" => Move(LineBelow),
		"cmd-left" => Move(RowStart),
		"cmd-right" => Move(RowEnd),
		"cmd-up" => Move(TextStart),
		"cmd-down" => Move(TextEnd),
		"alt-pageup" => Move(PageUp),
		"alt-pagedown" => Move(PageDown),
		"ctrl-b" => Move(Left),
		"ctrl-f" => Move(Right),
		"ctrl-p" => Move(Up),
		"ctrl-n" => Move(Down),
		"ctrl-a" => Move(LineStart),
		"ctrl-e" => Move(LineEnd),
		"ctrl-v" => Move(PageDown),
		"ctrl-alt-b" => Move(WordLeft),
		"ctrl-alt-f" => Move(WordRight),

		"shift-left" => Select(Left),
		"shift-right" => Select(Right),
		"shift-up" => Select(Up),
		"shift-down" => Select(Down),
		"alt-shift-left" => Select(WordLeft),
		"alt-shift-right" => Select(WordRight),
		"alt-shift-up" => Select(LineAbove),
		"alt-shift-down" => Select(LineBelow),
		"cmd-shift-left" => Select(RowStart),
		"cmd-shift-right" => Select(RowEnd),
		"cmd-shift-up" => Select(TextStart),
		"cmd-shift-down" => Select(TextEnd),
		"shift-home" => Select(TextStart),
		"shift-end" => Select(TextEnd),
		"shift-pageup" => Select(PageUp),
		"shift-pagedown" => Select(PageDown),
		"ctrl-shift-b" => Select(Left),
		"ctrl-shift-f" => Select(Right),
		"ctrl-shift-p" => Select(Up),
		"ctrl-shift-n" => Select(Down),
		"ctrl-shift-a" => Select(LineStart),
		"ctrl-shift-e" => Select(LineEnd),
		"cmd-a" => SelectAll,

		"home" => Scroll(ScrollTo::Start),
		"end" => Scroll(ScrollTo::End),
		"pageup" => Scroll(ScrollTo::PageAbove),
		"pagedown" => Scroll(ScrollTo::PageBelow),

		"backspace" => Erase(Left),
		"shift-backspace" => Erase(Left),
		"ctrl-backspace" => Erase(Left),
		"ctrl-h" => Erase(Left),
		"delete" => Erase(Right),
		"ctrl-d" => Erase(Right),
		"alt-backspace" => Erase(WordLeft),
		"ctrl-alt-backspace" => Erase(WordLeft),
		"alt-delete" => Erase(WordRight),
		"cmd-backspace" => Erase(RowStart),
		"cmd-delete" => Erase(RowEnd),
		"ctrl-k" => Erase(LineEnd),
		"ctrl-y" => Yank,
		"ctrl-t" => Transpose,
		"ctrl-o" => OpenLine,

		"cmd-z" => Undo,
		"cmd-shift-z" => Redo,
		"cmd-x" => Cut,
		"cmd-c" => Copy,
		"cmd-v" => Paste,
		"cmd-shift-v" => Paste,
		"cmd-alt-shift-v" => Paste,

		"enter" => Enter,
		"shift-enter" => Newline,
		"alt-enter" => Newline,
		"cmd-enter" => Send,
		"escape" => Cancel,
		"tab" => Tab,
		"ctrl-cmd-space" => ShowCharacters,
	}
}

/// What the system does for «Start Dictation» in the Edit menu. No header has it, so another version
/// may not.
pub fn can_dictate() -> bool {
	AnyClass::get(c"NSApplication")
		.is_some_and(|class| class.instance_method(sel!(startDictation:)).is_some())
}

/// Has to be called in the main thread, and outside of what the window is doing: the system asks it
/// for its text at once.
pub fn dictate() {
	let Some(class) = AnyClass::get(c"NSApplication").filter(|_| can_dictate()) else {
		return;
	};
	// SAFETY: views live in the main thread, and both take and return what is written here.
	unsafe {
		let app: *mut AnyObject = msg_send![class, sharedApplication];
		let sender: *mut AnyObject = std::ptr::null_mut();
		let () = msg_send![app, startDictation: sender];
	}
}

/// The system keeps no text selected apart from the clipboard.
pub fn keep_selected(_: impl FnOnce() -> String, _: &App) {}
pub fn selected_elsewhere(_: &App) -> Option<String> {
	None
}
