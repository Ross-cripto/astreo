//! What the keyboard does. A screen adds its actions and keys here and handles them in its view.

use astreo_ui::{CODE, MARKDOWN, code_keys, markdown_keys};
use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, NoAction, actions};

actions!(
	astreo,
	[
		NewTask,
		Search,
		OpenSettings,
		CloseLayer,
		ToggleSidebar,
		TogglePanel,
		ShowChanges,
		ShowAudit,
		ShowFiles,
		ShowPreview,
		ShowTerminal,
		StopAgent,
		ChooseBackground,
		NextFile,
		PreviousFile,
		MarkRead,
		Continue,
		GoForward,
		GoBack,
		Skip,
		UndoClose,
		PreviousRow,
		NextRow,
		FirstRow,
		LastRow,
		OpenRow,
		CloseRow,
		ChooseRow,
		CloseFile,
		PageEscape,
		PageReload,
		PageBack,
		PageForward,
		PageAddress,
		Quit,
		About,
		ShowNotices,
		AddProject,
		CloseWindow,
		Minimize,
		Zoom,
		HideApp,
		HideOthers,
		ShowAll,
		OpenHelp,
		ReportProblem,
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
/// A list that the arrows go through: the files of a project, its history.
pub const ROWS: &str = "Rows";
/// The open files of a project.
pub const FILES: &str = "Files";
/// A page of a browser. Every other key that is pressed in it is for the page.
pub const PAGE: &str = "Page";
/// A page with what is around it.
pub const PAGE_BAR: &str = "PageBar";
/// A terminal with the keyboard, as its view calls itself: what is written there is for its program.
pub const TERMINAL: &str = "Terminal";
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
		key("secondary-shift-b", ChooseBackground, None, cx),
		key("secondary-1", ShowChanges, Some(TASK), cx),
		key("secondary-2", ShowAudit, Some(TASK), cx),
		key("secondary-3", ShowFiles, Some(TASK), cx),
		key("secondary-4", ShowPreview, Some(TASK), cx),
		key("secondary-t", ShowTerminal, Some(TASK), cx),
		key("escape", NoAction, Some(TERMINAL), cx),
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
		key("up", PreviousRow, Some(ROWS), cx),
		key("down", NextRow, Some(ROWS), cx),
		key("home", FirstRow, Some(ROWS), cx),
		key("end", LastRow, Some(ROWS), cx),
		key("right", OpenRow, Some(ROWS), cx),
		key("left", CloseRow, Some(ROWS), cx),
		key("enter", ChooseRow, Some(ROWS), cx),
		key("secondary-w", CloseFile, Some(FILES), cx),
		key("escape", PageEscape, Some(PAGE), cx),
		key("secondary-r", PageReload, Some(PAGE), cx),
		key("secondary-[", PageBack, Some(PAGE), cx),
		key("secondary-]", PageForward, Some(PAGE), cx),
		key("secondary-l", PageAddress, Some(PAGE_BAR), cx),
		key("secondary-c", code_keys::Copy, Some(CODE), cx),
		key("secondary-a", code_keys::SelectAll, Some(CODE), cx),
		key("up", code_keys::LineUp, Some(CODE), cx),
		key("down", code_keys::LineDown, Some(CODE), cx),
		key("pageup", code_keys::PageUp, Some(CODE), cx),
		key("pagedown", code_keys::PageDown, Some(CODE), cx),
		key("home", code_keys::Top, Some(CODE), cx),
		key("end", code_keys::Bottom, Some(CODE), cx),
		key("secondary-up", code_keys::Top, Some(CODE), cx),
		key("secondary-down", code_keys::Bottom, Some(CODE), cx),
		key("shift-left", code_keys::SelectLeft, Some(CODE), cx),
		key("shift-right", code_keys::SelectRight, Some(CODE), cx),
		key("shift-up", code_keys::SelectUp, Some(CODE), cx),
		key("shift-down", code_keys::SelectDown, Some(CODE), cx),
	]);
	if cfg!(target_os = "macos") {
		cx.bind_keys([
			key("secondary-w", CloseWindow, None, cx),
			key("secondary-m", Minimize, None, cx),
			key("secondary-h", HideApp, None, cx),
			key("secondary-alt-h", HideOthers, None, cx),
		]);
	} else {
		// There is no menu bar to find it in.
		cx.bind_keys([key("f1", About, None, cx)]);
	}
	// Where the keys of the app are with Ctrl, the same ones are of the shell.
	if !cfg!(target_os = "macos") {
		let of_the_shell = ["ctrl-n", "ctrl-k", "ctrl-b", "ctrl-t", "ctrl-q"];
		cx.bind_keys(of_the_shell.map(|keys| key(keys, NoAction, Some(TERMINAL), cx)));
	}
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
