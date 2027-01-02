use std::time::SystemTime;

use astreo_engine::{
	Brought, Data, Engine, Look, Origin, Part, Project, ProjectId, Reached, Task, TaskId,
	TaskState, Update, World, reach::ProjectFile,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::screens::home::starter::Starter;

const THIS: TaskId = TaskId(1);

struct Page {
	field: Entity<Field>,
	bring: Entity<Bring>,
}

impl Render for Page {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.child(self.bring.clone())
			.child(self.field.clone())
	}
}

struct Desk<'a> {
	state: Entity<AppState>,
	page: Entity<Page>,
	cx: &'a mut VisualTestContext,
}

fn world() -> World {
	let task = |id, title: &str| {
		Arc::new(Task {
			id: TaskId(id),
			project: ProjectId(1),
			title: title.into(),
			agent: Default::default(),
			state: TaskState::Paused,
			changed_at: SystemTime::now(),
			branch: None,
		})
	};
	World {
		projects: vec![Arc::new(Project {
			id: ProjectId(1),
			name: "recipes".into(),
			path: "/nowhere/recipes".into(),
			look: Look::ALL[0],
			origin: Origin::Own,
			missing: false,
			git: true,
			tasks: vec![
				task(1, "Print the recipes"),
				task(2, "Photos that don't load"),
			],
		})],
		..World::default()
	}
}

fn files(paths: &[&str]) -> Arc<[ProjectFile]> {
	let file = |path: &&str| ProjectFile {
		path: (*path).into(),
		size: None,
	};
	paths.iter().map(file).collect()
}

fn open(cx: &mut TestAppContext) -> Desk<'_> {
	cx.update(crate::prepare);
	let data = Data {
		world: world(),
		..Data::default()
	};
	// What the engine says is told here instead, in order.
	let (engine, _) = Engine::start(data);
	let state = cx.new(|cx| AppState::new(engine, cx));
	let (page, cx) = cx.add_window_view(|window, cx| {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let (state, beside) = (state.clone(), Beside::Task(THIS));
		let bring = cx.new(|cx| Bring::new(state, field.clone(), beside, window, cx));
		Page { field, bring }
	});
	cx.update(|window, cx| {
		window.activate_window();
		window.focus(&page.read(cx).field.focus_handle(cx), cx);
	});
	let mut desk = Desk { state, page, cx };
	desk.hear(Update::World(world().into()));
	let paths = ["src/Photo.tsx", "src/print.css", "src/photos/list.ts"];
	desk.reached(Reached::Files(Beside::Project(ProjectId(1)), files(&paths)));
	desk
}

impl Desk<'_> {
	fn hear(&mut self, update: Update) {
		self.state
			.update(self.cx, |state, cx| state.apply(update, cx));
		self.cx.run_until_parked();
	}

	fn reached(&mut self, reached: Reached) {
		self.hear(Update::Reached(reached));
	}

	fn written(&mut self) -> Written {
		let bring = self.page.read_with(self.cx, |page, _| page.bring.clone());
		bring.read_with(self.cx, |bring, cx| bring.written(cx))
	}

	fn shown(&mut self) -> Vec<String> {
		let bring = self.page.read_with(self.cx, |page, _| page.bring.clone());
		bring.read_with(self.cx, |bring, _| {
			bring.items().map(|item| item.name().to_string()).collect()
		})
	}
}

fn text(text: &str) -> Part {
	Part::Text(text.into())
}

fn file(path: &str) -> Part {
	Part::Brought(Brought::File { path: path.into() })
}

#[gpui::test]
fn what_is_brought_before_a_task_starts_waits_with_its_draft(cx: &mut TestAppContext) {
	cx.update(crate::prepare);
	let mut world = world();
	let mut shop = (*world.projects[0]).clone();
	(shop.id, shop.name, shop.tasks) = (ProjectId(2), "shop".into(), Vec::new());
	world.projects.push(shop.into());
	let data = Data {
		world: world.clone(),
		..Data::default()
	};
	let (engine, _) = Engine::start(data);
	let state = cx.new(|cx| AppState::new(engine, cx));
	let here = Beside::Project(ProjectId(1));
	state.update(cx, |state, cx| {
		state.apply(Update::World(world.into()), cx);
		let files = files(&["src/Photo.tsx"]);
		state.apply(Update::Reached(Reached::Files(here, files)), cx);
		state.start_in(ProjectId(1), cx);
	});
	let (starter, cx) = {
		let state = state.clone();
		cx.add_window_view(|window, cx| Starter::new(None, state, window, cx))
	};
	cx.update(|window, cx| {
		window.activate_window();
		window.focus(&starter.focus_handle(cx), cx);
	});
	cx.simulate_input("look at @phot");
	cx.simulate_keystrokes("enter");
	let draft = |cx: &mut VisualTestContext, project| {
		state.read_with(cx, |state, _| state.draft(ProjectId(project)).trimmed())
	};
	let brought = Written::new([text("look at "), file("src/Photo.tsx")]);
	assert_eq!(draft(cx, 1), brought);
	// In another project that file is not there: it stays as what it says.
	starter.update(cx, |starter, cx| starter.choose_project(ProjectId(2), cx));
	assert_eq!(draft(cx, 2), "look at src/Photo.tsx".into());
	assert!(draft(cx, 1).is_empty());
}

#[gpui::test]
fn what_is_chosen_takes_the_place_of_what_was_written(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("look at @phot");
	assert_eq!(
		desk.shown(),
		["Photo.tsx", "Photos that don't load"],
		"a folder with that name does not count when there is a name with it"
	);
	desk.cx.simulate_keystrokes("enter");
	desk.cx.simulate_input("and @phot");
	desk.cx.simulate_keystrokes("down enter");
	let task = Brought::Task {
		id: TaskId(2),
		title: "Photos that don't load".into(),
	};
	assert_eq!(
		desk.written(),
		Written::new([
			text("look at "),
			file("src/Photo.tsx"),
			text(" and "),
			Part::Brought(task),
		])
	);
}

#[gpui::test]
fn some_lines_are_chosen_with_the_keys(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("@print.css");
	desk.cx.simulate_keystrokes("right");
	let line = |text: &str| astreo_engine::CodeText {
		text: text.into(),
		..Default::default()
	};
	desk.reached(Reached::Lines {
		beside: Beside::Task(THIS),
		path: "src/print.css".into(),
		lines: Some(["a", "b", "c", "d"].map(line).into()),
	});
	desk.cx
		.simulate_keystrokes("down right down down down down enter");
	let lines = Brought::Lines {
		path: "src/print.css".into(),
		first: 2,
		last: 4,
	};
	assert_eq!(desk.written(), Written::new([Part::Brought(lines)]));
}

#[gpui::test]
fn the_files_of_the_copy_of_the_task_are_the_ones_it_finds(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.reached(Reached::Files(
		Beside::Task(THIS),
		files(&["src/PhotoOfTheTask.tsx"]),
	));
	desk.cx.simulate_input("@photo");
	assert!(desk.shown().contains(&"PhotoOfTheTask.tsx".into()));
	assert!(!desk.shown().contains(&"Photo.tsx".into()));
}

#[gpui::test]
fn what_is_pasted_goes_in_when_it_has_been_copied(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("like this ");
	let bring = desk.page.read_with(desk.cx, |page, _| page.bring.clone());
	let pasted = ["one.png", "gone.png", "two.png"].map(|name| std::path::PathBuf::from(name));
	desk.cx.update(|window, cx| {
		let paths = ExternalPaths(pasted.into_iter().collect());
		bring.update(cx, |bring, cx| bring.take_files(&paths, window, cx));
	});
	let copy = |name: &str| Brought::Copy {
		path: name.into(),
		name: name.into(),
	};
	// They arrive in any order, and one can't be read.
	for (ticket, brought) in [
		(3, Some(copy("two.png"))),
		(2, None),
		(1, Some(copy("one.png"))),
	] {
		assert!(bring.read_with(desk.cx, |bring, _| bring.is_waiting()));
		desk.reached(Reached::Copied { ticket, brought });
	}
	assert!(!bring.read_with(desk.cx, |bring, _| bring.is_waiting()));
	assert_eq!(
		desk.written(),
		Written::new([
			text("like this "),
			Part::Brought(copy("one.png")),
			text(" "),
			Part::Brought(copy("two.png")),
		])
	);
}

#[gpui::test]
fn what_waits_for_a_paste_goes_only_as_it_was_sent(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	let bring = desk.page.read_with(desk.cx, |page, _| page.bring.clone());
	let mut send = |ticket: u64, name: Option<&str>, before: &dyn Fn(&mut Desk)| {
		desk.cx.update(|window, cx| {
			let paths = ExternalPaths([std::path::PathBuf::from("one.png")].into_iter().collect());
			bring.update(cx, |bring, cx| {
				bring.take_files(&paths, window, cx);
				assert!(!bring.may_go(cx));
				assert!(!bring.goes_now(cx));
			});
		});
		before(&mut desk);
		let brought = name.map(|name| Brought::Copy {
			path: name.into(),
			name: name.into(),
		});
		desk.reached(Reached::Copied { ticket, brought });
		bring.update(desk.cx, |bring, cx| bring.goes_now(cx))
	};
	assert!(send(1, Some("one.png"), &|_| {}));
	assert!(!send(2, Some("one.png"), &|desk| desk
		.cx
		.simulate_input("or not")));
	assert!(!send(3, None, &|_| {}));
	assert!(!send(4, Some("one.png"), &|desk| {
		let bring = desk.page.read_with(desk.cx, |page, _| page.bring.clone());
		let other = Beside::Project(ProjectId(2));
		bring.update(desk.cx, |bring, cx| bring.set_beside(other, cx));
	}));
}
