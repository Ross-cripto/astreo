//! What a notice asks of macOS.
//!
//! Focus and Do Not Disturb are not honoured: macOS tells an app about them only if it is signed
//! with the capability of communication notifications, which Astreo is not.

use std::cell::RefCell;

use gpui::{
	App, Bounds, Entity, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
	WindowOptions, point, px, size,
};
use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
	NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
	NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey, NSApplication,
	NSEvent, NSRequestUserAttentionType, NSScreen, NSSound, NSView, NSWindow,
};
use objc2_foundation::{NSData, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::Alerts;
use crate::state::AppState;

thread_local! {
	/// The part of the screen the window of the notices hangs from, chosen when it opens.
	static SCREEN: RefCell<Option<NSRect>> = const { RefCell::new(None) };
}

pub fn init(_: WeakEntity<Alerts>, _: &mut App) {}

/// The window is placed by [`fit`], on the screen the person is on.
pub fn options(width: f32, height: f32, _: &mut App) -> WindowOptions {
	SCREEN.set(screen_in_use());
	WindowOptions {
		window_bounds: Some(WindowBounds::Windowed(Bounds {
			// Out of sight until it is placed.
			origin: point(px(-2. * width), px(0.)),
			size: size(px(width), px(height)),
		})),
		titlebar: None,
		focus: false,
		show: true,
		kind: WindowKind::PopUp,
		is_movable: false,
		is_resizable: false,
		is_minimizable: false,
		window_background: WindowBackgroundAppearance::Transparent,
		..WindowOptions::default()
	}
}

/// The screen with the pointer, without its menu bar, its notch and its Dock.
fn screen_in_use() -> Option<NSRect> {
	let main = MainThreadMarker::new()?;
	let pointer = NSEvent::mouseLocation();
	let has_pointer = |screen: &NSScreen| {
		let frame = screen.frame();
		pointer.x >= frame.origin.x
			&& pointer.x < frame.origin.x + frame.size.width
			&& pointer.y >= frame.origin.y
			&& pointer.y <= frame.origin.y + frame.size.height
	};
	NSScreen::screens(main)
		.iter()
		.find(|screen| has_pointer(screen))
		.or_else(|| NSScreen::mainScreen(main))
		.map(|screen| screen.visibleFrame())
}

fn native(window: &Window) -> Option<Retained<NSWindow>> {
	let handle = HasWindowHandle::window_handle(window).ok()?;
	let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
		return None;
	};
	// SAFETY: the handle is of a window that is open, so its view is alive.
	let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
	view.window()
}

pub fn prepare(window: &mut Window) {
	let Some(window) = native(window) else { return };
	// Closing Astreo's window hides the app, and what is told then is what matters most.
	window.setCanHide(false);
	// The notices draw their own shadows.
	window.setHasShadow(false);
}

/// Puts the window at the top right of its screen, as tall as said.
pub fn fit(window: &mut Window, width: f32, height: f32, cx: &mut App) {
	let (Some(native), Some(screen)) = (native(window), SCREEN.with_borrow(|screen| *screen))
	else {
		return;
	};
	let height = f64::from(height).min(screen.size.height);
	let width = f64::from(width);
	let frame = NSRect::new(
		NSPoint::new(
			screen.origin.x + screen.size.width - width,
			screen.origin.y + screen.size.height - height,
		),
		NSSize::new(width, height),
	);
	let now = native.frame();
	if (now.origin.x - frame.origin.x).abs() < 1.
		&& (now.origin.y - frame.origin.y).abs() < 1.
		&& (now.size.height - height).abs() < 1.
	{
		return;
	}
	// Moving it tells the window of it at once, which can't happen while the window is in use.
	cx.foreground_executor()
		.spawn(async move {
			native.setFrame_display(frame, true);
			native.orderFrontRegardless();
		})
		.detach();
}

fn app() -> Option<Retained<NSApplication>> {
	MainThreadMarker::new().map(NSApplication::sharedApplication)
}

pub fn badge(count: usize) {
	let Some(app) = app() else { return };
	let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
	app.dockTile().setBadgeLabel(label.as_deref());
}

pub fn bounce() {
	if let Some(app) = app() {
		app.requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
	}
}

/// Has the screen reader say it, wherever its cursor is.
pub fn announce(text: &str) {
	let Some(app) = app() else { return };
	let text = NSString::from_str(text);
	// NSAccessibilityPriorityMedium.
	let priority = NSNumber::new_isize(50);
	// SAFETY: the keys are constants of AppKit, and each value is of the kind its key takes.
	unsafe {
		let keys = [NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey];
		let values: [&AnyObject; 2] = [&text, &priority];
		let info = NSDictionary::from_slices(&keys, &values);
		NSAccessibilityPostNotificationWithUserInfo(
			&app,
			NSAccessibilityAnnouncementRequestedNotification,
			Some(&info),
		);
	}
}

pub fn play(wav: &'static [u8], _: &mut App) {
	thread_local! {
		static SOUND: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
	}
	SOUND.with_borrow_mut(|sound| {
		if sound.is_none() {
			*sound = NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(wav));
		}
		if let Some(sound) = sound {
			sound.play();
		}
	});
}

/// macOS always has a window for them.
pub fn without_window(_: &Entity<AppState>, _: &mut App) {}

pub fn changed(_: &Entity<AppState>, _: &mut App) {}
