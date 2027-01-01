//! A terminal of a task as the person uses it: from the keys of the window to the files of its copy,
//! behind a real wall.

use std::{
	fs,
	path::{Path, PathBuf},
	process::Command as Program,
	time::{Duration, Instant},
};

use astreo::{AppState, Screen, Workspace};
use astreo_engine::{
	Agent, Command, Engine, Start, TaskId,
	terminal::{Session, Stage},
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

#[gpui::test]
fn the_keyboard_opens_renames_and_closes_it(cx: &mut TestAppContext) {
	cx.executor().allow_parking();
	let folder = tempfile::tempdir().unwrap();
	let project = project(folder.path());
	let engine = Engine::open(&folder.path().join("astreo.db")).unwrap();
	let state = cx.update(|cx| {
		astreo::prepare(cx);
		astreo::start(engine, cx)
	});
	let of_window = state.clone();
	let (_, cx) = cx.add_window_view(|window, cx| Workspace::new(of_window, window, cx));
	cx.simulate_resize(size(px(1440.), px(900.)));
	let task = open_task(&state, &project, cx);

	cx.simulate_keystrokes("secondary-t");
	let is_open =
		|sessions: &[Session]| matches!(sessions, [only] if matches!(only.stage, Stage::Open(_)));
	wait(cx, "the terminal", |cx| {
		is_open(&terminals(&state, task, cx))
	});
	write(cx, "echo hola > visto");
	let mut copy = None;
	wait(cx, "what it wrote", |_| {
		copy = find(folder.path(), "visto");
		copy.is_some()
	});
	assert!(!project.join("visto").exists());

	// Its name opens what can be done with it, and the first is another name.
	let name = point(px(1350.), px(58.));
	cx.simulate_click(name, Modifiers::default());
	cx.simulate_keystrokes("enter");
	cx.simulate_input("servidor");
	cx.simulate_keystrokes("enter");
	wait(cx, "the new name", |cx| {
		let sessions = terminals(&state, task, cx);
		sessions[0].name.as_deref() == Some("servidor")
	});
	// The keyboard is in the terminal again.
	write(cx, "echo hola > otra");
	wait(cx, "what it wrote then", |_| {
		copy.as_ref().unwrap().with_file_name("otra").exists()
	});

	cx.simulate_click(name, Modifiers::default());
	cx.simulate_keystrokes("down enter");
	wait(cx, "its end", |cx| terminals(&state, task, cx).is_empty());
	cx.simulate_keystrokes("secondary-t");
	wait(cx, "another one", |cx| {
		is_open(&terminals(&state, task, cx))
	});
}

fn project(folder: &Path) -> PathBuf {
	let project = folder.join("recetario");
	fs::create_dir(&project).unwrap();
	fs::write(project.join("leeme.txt"), "hola\n").unwrap();
	for arguments in [
		&["init", "-q", "-b", "main"][..],
		&["config", "user.name", "Ada"],
		&["config", "user.email", "ada@example.com"],
		&["add", "."],
		&["commit", "-q", "-m", "start"],
	] {
		let git = Program::new("git")
			.arg("-C")
			.arg(&project)
			.args(arguments)
			.status();
		assert!(git.unwrap().success());
	}
	project
}

fn open_task(state: &Entity<AppState>, project: &Path, cx: &mut VisualTestContext) -> TaskId {
	let path = project.to_path_buf();
	state.read_with(cx, |state, _| state.send(Command::AddProject { path }));
	wait(cx, "the project", |cx| {
		state.read_with(cx, |state, _| !state.world.projects.is_empty())
	});
	state.read_with(cx, |state, _| {
		state.send(Command::NewTask {
			project: state.world.projects[0].id,
			text: "Imprimir".into(),
			// Astreo can't start this one, so nothing of the person's runs here.
			agent: Agent::Cursor,
			model: None,
			base: Start::DefaultBranch,
		});
	});
	let first = |cx: &mut VisualTestContext| {
		state.read_with(cx, |state, _| {
			state.world.tasks().next().map(|task| task.id)
		})
	};
	wait(cx, "the task", |cx| first(cx).is_some());
	let task = first(cx).unwrap();
	state.update(cx, |state, cx| state.open(Screen::Task(task), cx));
	cx.run_until_parked();
	task
}

fn terminals(state: &Entity<AppState>, task: TaskId, cx: &mut VisualTestContext) -> Vec<Session> {
	state.read_with(cx, |state, _| state.terminals(task).to_vec())
}

fn write(cx: &mut VisualTestContext, line: &str) {
	cx.simulate_input(line);
	cx.simulate_keystrokes("enter");
}

/// The engine and the shell are of other threads: what they do is waited for.
fn wait(
	cx: &mut VisualTestContext,
	what: &str,
	mut is_so: impl FnMut(&mut VisualTestContext) -> bool,
) {
	let start = Instant::now();
	loop {
		cx.run_until_parked();
		if is_so(cx) {
			return;
		}
		assert!(
			start.elapsed() < Duration::from_secs(30),
			"{what} never came"
		);
		std::thread::sleep(Duration::from_millis(5));
	}
}

fn find(folder: &Path, name: &str) -> Option<PathBuf> {
	let inside = fs::read_dir(folder).ok()?.flatten();
	inside
		.into_iter()
		.find_map(|entry| match entry.file_type() {
			Ok(kind) if kind.is_dir() => find(&entry.path(), name),
			_ => (entry.file_name() == name).then(|| entry.path()),
		})
}
