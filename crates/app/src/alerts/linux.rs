//! What a notice asks of Linux: a window where the desktop lets one be put in a corner, and the
//! notices of the desktop where it does not.

use std::{
	cell::{Cell, RefCell},
	io::Write,
	process::{Command as Process, Stdio},
};

use astreo_engine::{About, Command, NoticeCommand, Say};
use gpui::{
	App, Bounds, Entity, SharedString, SystemNotification, SystemNotificationAction, WeakEntity,
	Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
	layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
	point, px, size,
};

use super::{Alerts, card};
use crate::{
	state::{AppState, Screen},
	text,
};

thread_local! {
	/// The desktop gave no window, so its own notices are used from then on.
	static OF_THE_DESKTOP: Cell<bool> = const { Cell::new(false) };
	/// The tags of the notices of the desktop that are up.
	static UP: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub fn init(alerts: WeakEntity<Alerts>, cx: &mut App) {
	cx.set_app_identity("app.astreo.Astreo", "Astreo");
	cx.on_system_notification_response(move |response, cx| {
		let Ok(serial) = response.tag.parse::<u64>() else {
			return;
		};
		alerts
			.update(cx, |alerts, cx| {
				let state = alerts.state.read(cx);
				let Some(alert) = state.inbox.alerts.iter().find(|it| it.serial == serial) else {
					// The one that says several waited.
					return alerts.open(Screen::Board, cx);
				};
				let chosen = response
					.action_id
					.as_ref()
					.and_then(|action| action.parse::<usize>().ok());
				if let (
					About::Task(task),
					Say::Question {
						question, options, ..
					},
					Some(index),
				) = (alert.about, &alert.say, chosen)
					&& let Some(text) = options.get(index)
				{
					state.send(Command::Answer {
						task,
						question: *question,
						text: text.clone(),
					});
					state.send(Command::Notice(NoticeCommand::Dismiss(serial)));
					return;
				}
				let screen = match alert.about {
					About::Task(task) => Screen::Task(task),
					About::Bot(bot) => Screen::Bot(bot),
				};
				state.send(Command::Notice(NoticeCommand::Dismiss(serial)));
				alerts.open(screen, cx);
			})
			.ok();
	});
}

pub fn options(width: f32, height: f32, cx: &mut App) -> WindowOptions {
	let kind = if cx.compositor_name() == "Wayland" {
		WindowKind::LayerShell(LayerShellOptions {
			namespace: "astreo-notices".into(),
			layer: Layer::Overlay,
			anchor: Anchor::TOP | Anchor::RIGHT,
			exclusive_zone: None,
			exclusive_edge: None,
			margin: None,
			keyboard_interactivity: KeyboardInteractivity::OnDemand,
		})
	} else {
		WindowKind::PopUp
	};
	// Under Wayland the anchor places it; X11 takes what is said here.
	let screen = cx.primary_display().map(|display| display.visible_bounds());
	let right = screen.map_or(px(width), |screen| screen.right());
	let top = screen.map_or(px(0.), |screen| screen.top());
	WindowOptions {
		window_bounds: Some(WindowBounds::Windowed(Bounds {
			origin: point(right - px(width), top),
			size: size(px(width), px(height)),
		})),
		titlebar: None,
		focus: false,
		show: true,
		kind,
		is_movable: false,
		is_resizable: false,
		is_minimizable: false,
		window_background: WindowBackgroundAppearance::Transparent,
		window_decorations: Some(WindowDecorations::Client),
		app_id: Some("app.astreo.Astreo".into()),
		..WindowOptions::default()
	}
}

pub fn prepare(_: &mut Window) {
	// A window was asked for, and the desktop may still refuse it.
}

pub fn fit(window: &mut Window, width: f32, height: f32, _: &mut App) {
	let wanted = size(px(width), px(height));
	if window.viewport_size() != wanted {
		window.resize(wanted);
	}
}

/// The desktops have no common way to count on the icon of an app.
pub fn badge(_: usize) {}

pub fn bounce() {}

/// The card has the role of an alert, which is what is read aloud.
pub fn announce(_: &str) {}

/// With the player of the system, if it has one.
pub fn play(wav: &'static [u8], cx: &mut App) {
	cx.background_executor()
		.spawn(async move {
			for player in ["pw-play", "paplay", "aplay"] {
				let child = Process::new(player)
					.arg("-")
					.stdin(Stdio::piped())
					.stdout(Stdio::null())
					.stderr(Stdio::null())
					.spawn();
				let Ok(mut child) = child else { continue };
				if let Some(mut input) = child.stdin.take() {
					input.write_all(wav).ok();
				}
				if child.wait().is_ok_and(|status| status.success()) {
					return;
				}
			}
		})
		.detach();
}

pub fn without_window(state: &Entity<AppState>, cx: &mut App) {
	OF_THE_DESKTOP.set(true);
	changed(state, cx);
}

/// Keeps the notices of the desktop as the inbox, where they are used.
pub fn changed(state: &Entity<AppState>, cx: &mut App) {
	if !OF_THE_DESKTOP.get() {
		return;
	}
	let state = state.read(cx);
	let inbox = state.inbox.clone();
	let mut wanted = Vec::new();
	for alert in &inbox.alerts {
		let card = card::card(alert, state, cx);
		let actions = card
			.buttons
			.iter()
			.enumerate()
			.map(|(index, button)| {
				let label: SharedString = match button {
					card::Button::Plan => text::alerts::see_plan(cx).into(),
					card::Button::Answer => text::alerts::answer(cx).into(),
					card::Button::Option(option) => option.clone().into(),
				};
				let id = match button {
					card::Button::Option(_) => index.to_string(),
					card::Button::Plan | card::Button::Answer => "open".into(),
				};
				SystemNotificationAction {
					id: id.into(),
					label,
				}
			})
			.collect();
		let title = match &card.project {
			Some(project) => format!("{} · {project}", card.title),
			None => card.title.clone(),
		};
		// Desktops may read marks in the body.
		let body = card.said.replace('&', "&amp;").replace('<', "&lt;");
		wanted.push((alert.serial, title, body, actions));
	}
	if let Some(missed) = &inbox.missed {
		let names: Vec<String> = missed
			.about
			.iter()
			.map(|&about| card::name(about, state))
			.collect();
		let title = text::alerts::waiting(missed.about.len(), cx);
		wanted.push((missed.serial, title, names.join(", "), Vec::new()));
	}
	let up = UP.with_borrow(Vec::clone);
	for serial in up
		.iter()
		.filter(|&serial| wanted.iter().all(|it| it.0 != *serial))
	{
		cx.dismiss_system_notification(&serial.to_string()).detach();
	}
	UP.set(wanted.iter().map(|it| it.0).collect());
	for (serial, title, body, actions) in wanted {
		if !up.contains(&serial) {
			cx.show_system_notification(SystemNotification {
				tag: serial.to_string().into(),
				title: title.into(),
				body: body.into(),
				actions,
			});
		}
	}
}
