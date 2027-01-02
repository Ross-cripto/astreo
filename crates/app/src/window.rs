//! What the window does as a window of the system: how it closes.

use gpui::{App, Window};

/// Closing the window leaves the app open on macOS, as there it is the app that is quit. The
/// window is only hidden, so what was being written is still there when the Dock brings it back.
pub fn close(window: &mut Window, cx: &mut App) {
	if cfg!(target_os = "macos") {
		cx.hide();
	} else {
		window.remove_window();
	}
}

/// Makes the button of the system that closes the window do what [`close`] does.
pub fn keep_open(window: &mut Window, cx: &mut App) {
	if cfg!(target_os = "macos") {
		window.on_window_should_close(cx, |_, cx| {
			cx.hide();
			false
		});
	}
}

/// Puts the app and its window in front of the person.
pub fn bring_forward(cx: &mut App) {
	cx.activate(true);
	for window in cx.windows() {
		// A notice that is up is not the app.
		if window.downcast::<crate::alerts::Stack>().is_some() {
			continue;
		}
		window
			.update(cx, |_, window, _| window.activate_window())
			.ok();
	}
}
