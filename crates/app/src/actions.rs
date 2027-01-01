//! What the keyboard does. A screen adds its actions and keys here and handles them in its view.

use astreo_ui::{MARKDOWN, markdown_keys};
use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};

actions!(
	astreo,
	[
		NewTask,
		Search,
		OpenSettings,
		CloseLayer,
		ToggleSidebar,
		TogglePanel,
		StopAgent,
		NextFile,
		PreviousFile,
		MarkRead,
		Continue,
		GoForward,
		GoBack,
		Skip,
		UndoClose,
		Quit,
	]
);

/// Where the keys of the changed files work, so they don't get in the way of writing.
pub const CHANGES: &str = "Changes";
/// A task, where Escape stops its agent if nothing nearer wants it.
pub const TASK: &str = "Task";
/// The first time.
pub const WELCOME: &str = "Welcome";
/// The walk at the end of it.
pub const TOUR: &str = "Tour";
/// What is over the screen.
pub const LAYER: &str = "Layer";

pub fn init(cx: &mut App) {
	cx.bind_keys([
		key("secondary-n", NewTask, None, cx),
		key("secondary-k", Search, None, cx),
		key("secondary-,", OpenSettings, None, cx),
		key("escape", CloseLayer, Some(LAYER), cx),
		key("secondary-b", ToggleSidebar, None, cx),
		key("secondary-alt-b", TogglePanel, None, cx),
		key("escape", StopAgent, Some(TASK), cx),
		key("secondary-q", Quit, None, cx),
		key("j", NextFile, Some(CHANGES), cx),
		key("k", PreviousFile, Some(CHANGES), cx),
		key("v", MarkRead, Some(CHANGES), cx),
		key("enter", Continue, Some(WELCOME), cx),
		key("right", GoForward, Some(TOUR), cx),
		key("left", GoBack, Some(TOUR), cx),
		key("escape", Skip, Some(TOUR), cx),
		key("secondary-c", markdown_keys::Copy, Some(MARKDOWN), cx),
		key("secondary-a", markdown_keys::SelectAll, Some(MARKDOWN), cx),
		key("right", markdown_keys::NextLink, Some(MARKDOWN), cx),
		key("left", markdown_keys::PreviousLink, Some(MARKDOWN), cx),
		key("enter", markdown_keys::OpenLink, Some(MARKDOWN), cx),
	]);
	cx.on_action(|_: &Quit, cx| cx.quit());
}

/// Ties a key to an action, everywhere or only inside `place`. `secondary` is ⌘ on macOS and Ctrl
/// elsewhere.
fn key(keys: &str, action: impl Action, place: Option<&str>, cx: &App) -> KeyBinding {
	let place = place.map(|place| {
		KeyBindingContextPredicate::parse(place)
			.expect("the place is a name")
			.into()
	});
	KeyBinding::load(keys, Box::new(action), place, false, None, cx)
		.expect("the keys are written right")
}
