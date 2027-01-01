//! What can be done in a field from the keyboard. [`crate::init`] binds them to the keys of each
//! system in the `Field` context, and the app can bind others.

use gpui::{Action, App, actions};

use super::system;

pub(super) const CONTEXT: &str = "Field";

/// Where the caret can go from where it is. A line ends where the person pressed enter, and it can
/// take several rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
	Left,
	Right,
	Up,
	Down,
	WordLeft,
	WordRight,
	RowStart,
	RowEnd,
	LineStart,
	LineEnd,
	/// The start of the line, or of the one above when it is already there.
	LineAbove,
	/// The end of the line, or of the one below when it is already there.
	LineBelow,
	PageUp,
	PageDown,
	TextStart,
	TextEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollTo {
	Start,
	End,
	PageAbove,
	PageBelow,
}

#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = field, no_json)]
pub struct Move(pub Motion);

/// Moves the end of what is selected.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = field, no_json)]
pub struct Select(pub Motion);

/// Deletes what is selected, or else from the caret up to there.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = field, no_json)]
pub struct Erase(pub Motion);

/// Scrolls without moving the caret.
#[derive(Clone, Copy, Debug, PartialEq, Action)]
#[action(namespace = field, no_json)]
pub struct Scroll(pub ScrollTo);

actions!(
	field,
	[
		SelectAll,
		/// Puts back what was last deleted up to the end of a line.
		Yank,
		/// Swaps the characters around the caret.
		Transpose,
		/// Breaks the line and leaves the caret before the break.
		OpenLine,
		Undo,
		Redo,
		Cut,
		Copy,
		Paste,
		/// Sends, breaks the line or chooses from the menu, whichever the field does with enter.
		Enter,
		Newline,
		Send,
		Cancel,
		Tab,
		/// Opens the system's window of emoji and symbols.
		ShowCharacters,
	]
);

pub(crate) fn bind_keys(cx: &mut App) {
	cx.bind_keys(system::bindings(CONTEXT));
}
