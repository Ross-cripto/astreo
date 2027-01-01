//! Whether things move: what the person chose or what the computer says.

use astreo_engine::Motion;
use gpui::App;

use crate::chrome;

/// Asks the computer again when it is for the computer to say.
pub fn follow(motion: Motion, cx: &mut App) {
	// A drawing is always still.
	if chrome::is_drawing(cx) {
		return;
	}
	match motion {
		Motion::Always => cx.set_reduce_motion(false),
		Motion::Never => cx.set_reduce_motion(true),
		Motion::System => ask(cx),
	}
}

#[cfg(target_os = "macos")]
fn ask(cx: &mut App) {
	let still =
		objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
	cx.set_reduce_motion(still);
}

/// The desktops that follow GNOME keep it in its settings; the rest say nothing, and things move.
#[cfg(not(target_os = "macos"))]
fn ask(cx: &mut App) {
	let asked = cx.background_executor().spawn(async {
		std::process::Command::new("gsettings")
			.args(["get", "org.gnome.desktop.interface", "enable-animations"])
			.stdin(std::process::Stdio::null())
			.output()
			.is_ok_and(|said| said.stdout.trim_ascii() == b"false")
	});
	cx.spawn(async move |cx| {
		let still = asked.await;
		cx.update(|cx| cx.set_reduce_motion(still));
	})
	.detach();
}
