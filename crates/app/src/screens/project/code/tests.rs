use std::time::{Duration, Instant, SystemTime};

use astreo_engine::{Engine, TaskId, sample};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};

use super::*;
use crate::Workspace;

const HERE: Screen = Screen::Project(ProjectId(1), ProjectPage::Code);

/// Opens the code of the first project of the sample, in a window.
fn open(cx: &mut TestAppContext) -> (Entity<CodeScreen>, &mut VisualTestContext) {
	// The engine answers from its own thread.
	cx.executor().allow_parking();
	let state = cx.update(|cx| {
		crate::prepare(cx);
		let started = Engine::start(sample::data(SystemTime::now()));
		crate::start(started, cx)
	});
	let (workspace, cx) =
		cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));
	until(cx, |cx| {
		state.read_with(cx, |state, _| !state.world.projects.is_empty())
	});
	state.update(cx, |state, cx| state.open(HERE, cx));
	cx.run_until_parked();
	let screen: Entity<CodeScreen> =
		workspace.read_with(cx, |workspace, _| workspace.screen(HERE).unwrap());
	until(cx, |cx| {
		screen.read_with(cx, |screen, _| screen.file().is_some())
	});
	(screen, cx)
}

fn until(cx: &mut VisualTestContext, is_so: impl Fn(&mut VisualTestContext) -> bool) {
	let start = Instant::now();
	loop {
		cx.run_until_parked();
		if is_so(cx) {
			return;
		}
		assert!(
			start.elapsed() < Duration::from_secs(5),
			"it never happened"
		);
		std::thread::sleep(Duration::from_millis(2));
	}
}

fn paths(screen: &Entity<CodeScreen>, cx: &VisualTestContext) -> Vec<String> {
	screen.read_with(cx, |screen, cx| {
		let open = screen.open.iter();
		open.map(|open| open.view.read(cx).path().to_owned())
			.collect()
	})
}

#[gpui::test]
fn a_file_is_found_with_the_keyboard_alone(cx: &mut TestAppContext) {
	let (screen, cx) = open(cx);
	assert_eq!(paths(&screen, cx), ["src/receta/BotonPdf.tsx"]);
	// The tree has the keyboard, and what is typed on it is looked for.
	cx.simulate_keystrokes("p a s o s");
	cx.simulate_keystrokes("enter");
	// The file the app opened by itself leaves its place.
	assert_eq!(paths(&screen, cx), [sample::OPEN[0]]);
	// The tree has it again, whole, at the file that was opened.
	cx.simulate_keystrokes("down enter");
	assert_eq!(paths(&screen, cx), sample::OPEN[..2]);
	cx.simulate_keystrokes("secondary-w");
	assert_eq!(paths(&screen, cx), [sample::OPEN[0]]);
}

#[gpui::test]
fn the_file_chosen_in_the_search_opens_here(cx: &mut TestAppContext) {
	let (screen, cx) = open(cx);
	let state = screen.read_with(cx, |screen, _| screen.state.clone());
	for path in &sample::OPEN[..2] {
		state.update(cx, |state, cx| {
			state.open(Screen::Home, cx);
			state.open_file(ProjectId(1), (*path).into(), cx);
		});
		cx.run_until_parked();
	}
	assert_eq!(paths(&screen, cx), sample::OPEN[..2]);
}

#[gpui::test]
fn what_is_asked_about_some_lines_goes_to_the_task(cx: &mut TestAppContext) {
	let (screen, cx) = open(cx);
	cx.update(|window, cx| {
		screen.update(cx, |screen, cx| {
			screen.open(sample::OPEN[0].into(), window, cx);
		});
	});
	let file = screen.read_with(cx, |screen, _| screen.file().unwrap().clone());
	until(cx, |cx| file.read_with(cx, |file, _| file.has_lines()));
	let code = file.read_with(cx, |file, _| file.code().clone());
	cx.update(|window, cx| {
		window.focus(&code.focus_handle(cx), cx);
		code.update(cx, |code, cx| code.select_rows(4..11, cx));
	});
	cx.run_until_parked();
	cx.simulate_input("why?");
	cx.simulate_keystrokes("enter");
	let state = screen.read_with(cx, |screen, _| screen.state.clone());
	let said = |task: TaskId, cx: &mut VisualTestContext| {
		state.read_with(cx, |state, _| format!("{:?}", state.conversation(task)))
	};
	cx.run_until_parked();
	until(cx, |cx| {
		said(sample::PDF, cx)
			.contains(r#"Lines { path: "src/receta/Pasos.tsx", first: 5, last: 11 }"#)
	});
	assert!(code.read_with(cx, |code, _| code.selected_rows().is_none()));
}

#[gpui::test]
fn the_history_is_read_with_the_arrows(cx: &mut TestAppContext) {
	let (screen, cx) = open(cx);
	cx.update(|window, cx| {
		screen.update(cx, |screen, cx| screen.show_history(window, cx));
	});
	let commit = screen.read_with(cx, |screen, _| screen.commit().clone());
	let title = |cx: &mut VisualTestContext| {
		commit.read_with(cx, |commit, _| commit.title().unwrap_or_default())
	};
	until(cx, |cx| !title(cx).is_empty());
	let first = title(cx);
	cx.simulate_keystrokes("down");
	until(cx, |cx| title(cx) != first);
	cx.simulate_keystrokes("up up");
	until(cx, |cx| title(cx) == first);
}
