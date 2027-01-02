//! What is remembered, as the person changes it: from the keys of the window to what is kept.

use std::time::{Duration, Instant};

use astreo::{AppState, Layer, SettingsPage, Workspace};
use astreo_engine::{
	Engine,
	bots::{BotCommand, Owner},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

const FIRST_LINE: (f32, f32) = (900., 271.);
const WRITER: (f32, f32) = (700., 782.);

#[gpui::test]
fn a_line_is_told_changed_forgotten_and_brought_back(cx: &mut TestAppContext) {
	cx.executor().allow_parking();
	let folder = tempfile::tempdir().unwrap();
	let database = folder.path().join("astreo.db");
	let engine = Engine::open(&database).unwrap();
	let state = cx.update(|cx| {
		astreo::prepare(cx);
		astreo::start(engine, cx)
	});
	let of_window = state.clone();
	let (_, cx) = cx.add_window_view(|window, cx| Workspace::new(of_window, window, cx));
	cx.simulate_resize(size(px(1440.), px(900.)));
	// Only the window in use tells that a field was left.
	cx.update(|window, _| window.activate_window());
	state.update(cx, |state, cx| {
		state.show_layer(Some(Layer::Settings(SettingsPage::Memory)), cx);
	});
	cx.run_until_parked();

	click(cx, WRITER);
	cx.simulate_input("Short answers");
	cx.simulate_keystrokes("enter");
	remembers(cx, &state, &["Short answers"]);
	cx.simulate_input("One thing in each change");
	cx.simulate_keystrokes("enter");
	let both = ["One thing in each change", "Short answers"];
	remembers(cx, &state, &both);

	// With enter, and out of the field the key takes it back.
	click(cx, FIRST_LINE);
	cx.simulate_input(", only");
	cx.simulate_keystrokes("enter");
	remembers(cx, &state, &["One thing in each change, only", both[1]]);
	cx.simulate_keystrokes("secondary-z");
	remembers(cx, &state, &both);

	// By going somewhere else.
	click(cx, FIRST_LINE);
	cx.simulate_input("!");
	click(cx, WRITER);
	remembers(cx, &state, &["One thing in each change!", both[1]]);

	// What is not left written is not kept, and the page stays.
	click(cx, FIRST_LINE);
	cx.simulate_input("?");
	cx.simulate_keystrokes("escape");
	assert!(state.read_with(cx, |state, _| state.layer.is_some()));
	click(cx, WRITER);
	remembers(cx, &state, &["One thing in each change!", both[1]]);

	// Nothing in its place forgets it, and it comes back to where it was.
	click(cx, FIRST_LINE);
	cx.simulate_keystrokes("secondary-a backspace enter");
	remembers(cx, &state, &[both[1]]);
	cx.simulate_keystrokes("secondary-z");
	remembers(cx, &state, &["One thing in each change!", both[1]]);

	// What was being written when the page closes counts.
	click(cx, FIRST_LINE);
	cx.simulate_input("!");
	state.update(cx, |state, cx| state.show_layer(None, cx));
	remembers(cx, &state, &["One thing in each change!!", both[1]]);
}

#[gpui::test]
fn what_does_not_fit_stays_written(cx: &mut TestAppContext) {
	cx.executor().allow_parking();
	let folder = tempfile::tempdir().unwrap();
	let engine = Engine::open(&folder.path().join("astreo.db")).unwrap();
	let state = cx.update(|cx| {
		astreo::prepare(cx);
		astreo::start(engine, cx)
	});
	let of_window = state.clone();
	let (_, cx) = cx.add_window_view(|window, cx| Workspace::new(of_window, window, cx));
	cx.simulate_resize(size(px(1440.), px(900.)));
	let long = "a".repeat(Owner::Person.room() - 5);
	state.read_with(cx, |state, _| {
		state.send_bots(BotCommand::Write {
			owner: Owner::Person,
			line: None,
			text: long.clone(),
		});
	});
	remembers(cx, &state, &[&long]);
	state.update(cx, |state, cx| {
		state.show_layer(Some(Layer::Settings(SettingsPage::Memory)), cx);
	});
	cx.run_until_parked();
	click(cx, WRITER);
	cx.simulate_input("Longer");
	cx.simulate_keystrokes("enter");
	// It is still there to make it shorter.
	cx.simulate_keystrokes("backspace backspace enter");
	remembers(cx, &state, &["Long", &long]);
}

fn click(cx: &mut VisualTestContext, (x, y): (f32, f32)) {
	cx.simulate_click(point(px(x), px(y)), Modifiers::default());
	cx.run_until_parked();
}

/// The engine is of another thread: what it does is waited for.
#[track_caller]
fn remembers(cx: &mut VisualTestContext, state: &Entity<AppState>, lines: &[&str]) {
	let start = Instant::now();
	loop {
		cx.run_until_parked();
		let now: Vec<String> = state.read_with(cx, |state, _| {
			let lines = state.memory.of(Owner::Person);
			lines.map(|line| line.text.clone()).collect()
		});
		if now == lines {
			return;
		}
		assert!(
			start.elapsed() < Duration::from_secs(10),
			"it remembers {now:?}"
		);
		std::thread::sleep(Duration::from_millis(5));
	}
}
