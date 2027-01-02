use std::collections::HashMap;

use astreo_engine::{
	Data, Engine, Look, Origin, Project, ProjectId, Reached, Task, TaskId, TaskState, Update,
	World, reach::ProjectFile,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::Workspace;

struct Desk<'a> {
	state: Entity<AppState>,
	search: Entity<Search>,
	cx: &'a mut VisualTestContext,
}

fn world() -> World {
	let project = |id, name: &str, tasks: &[(i64, &str)]| {
		let tasks = tasks.iter().map(|(task, title)| {
			Arc::new(Task {
				id: TaskId(*task),
				project: ProjectId(id),
				title: (*title).into(),
				agent: Default::default(),
				state: TaskState::Paused,
				changed_at: SystemTime::now(),
				branch: None,
			})
		});
		Arc::new(Project {
			id: ProjectId(id),
			name: name.into(),
			path: format!("/nowhere/{name}").into(),
			look: Look::ALL[0],
			origin: Origin::Own,
			missing: false,
			git: true,
			tasks: tasks.collect(),
		})
	};
	World {
		projects: vec![
			project(1, "shop", &[(1, "Print the bill")]),
			project(2, "recipes", &[(2, "Print the recipes")]),
		],
		..World::default()
	}
}

fn open(cx: &mut TestAppContext) -> Desk<'_> {
	cx.update(crate::prepare);
	let data = Data {
		world: world(),
		..Data::default()
	};
	let (engine, _) = Engine::start(data);
	let state = cx.new(|cx| AppState::new(engine, cx));
	state.update(cx, |state, cx| {
		state.apply(Update::World(world().into()), cx);
		state.open(Screen::Task(TaskId(2)), cx);
		state.show_layer(Some(Layer::Search), cx);
	});
	let (search, cx) = {
		let state = state.clone();
		cx.add_window_view(|window, cx| Search::new(state, window, cx))
	};
	cx.update(|window, cx| {
		window.activate_window();
		window.focus(&search.focus_handle(cx), cx);
	});
	cx.run_until_parked();
	Desk { state, search, cx }
}

impl Desk<'_> {
	fn hear(&mut self, reached: Reached) {
		self.state.update(self.cx, |state, cx| {
			state.apply(Update::Reached(reached), cx);
		});
		self.cx.run_until_parked();
	}

	/// The keys of what was found, in order.
	fn shown(&mut self) -> Vec<String> {
		self.search.read_with(self.cx, |search, _| {
			search.rows.iter().filter_map(Row::key).collect()
		})
	}
}

fn files(paths: impl IntoIterator<Item = String>) -> Arc<[ProjectFile]> {
	let file = |path: String| ProjectFile {
		path: path.into(),
		size: None,
	};
	paths.into_iter().map(file).collect()
}

#[gpui::test]
fn the_project_in_sight_goes_before_the_others(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("print");
	assert_eq!(desk.shown(), ["task:2", "task:1"]);
	desk.cx.simulate_keystrokes("down enter");
	desk.state.read_with(desk.cx, |state, _| {
		assert_eq!(state.screen, Screen::Task(TaskId(1)));
		assert_eq!(state.layer, None);
	});
}

#[gpui::test]
fn what_arrives_later_leaves_the_person_where_they_were(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("print");
	desk.cx.simulate_keystrokes("down");
	let paths = (0..40).map(|index| format!("src/print_{index}.rs"));
	desk.hear(Reached::Files(Beside::Project(ProjectId(2)), files(paths)));
	let shown = desk.shown();
	assert_eq!(&shown[..2], ["task:2", "task:1"]);
	assert_eq!(shown.len(), 2 + FEW, "there is a row for the rest");
	desk.search.read_with(desk.cx, |search, _| {
		assert_eq!(
			search.chosen_row().and_then(Row::key).as_deref(),
			Some("task:1")
		);
	});
	// The row for the rest opens them all, in the same place.
	desk.cx.simulate_keystrokes("down down down down enter");
	assert_eq!(desk.shown().len(), 2 + 40);
}

#[gpui::test]
fn what_is_not_found_can_be_a_task(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	desk.cx.simulate_input("invoices");
	assert!(desk.shown().is_empty());
	desk.search.read_with(desk.cx, |search, _| {
		assert!(matches!(
			search.rows[..],
			[Row::Nothing, Row::NewTask(ProjectId(2))]
		));
	});
	desk.cx.simulate_keystrokes("enter");
	desk.state.read_with(desk.cx, |state, _| {
		assert_eq!((state.screen, state.layer), (Screen::Home, None));
		assert_eq!(state.draft(ProjectId(2)), "invoices".into());
	});
}

/// What the search offers to do, with its keys, when it is opened from there.
fn orders_from(
	screen: Screen,
	workspace: &Entity<Workspace>,
	cx: &mut VisualTestContext,
) -> HashMap<String, Option<String>> {
	workspace.update(cx, |workspace, cx| {
		let state = workspace.state().clone();
		state.update(cx, |state, cx| state.open(screen, cx));
	});
	cx.run_until_parked();
	cx.simulate_keystrokes("secondary-k");
	let orders = workspace.read_with(cx, |workspace, cx| {
		let search: Entity<Search> = workspace.layer().expect("the search is open");
		let orders = search.read(cx).orders.iter();
		orders
			.map(|order| (order.key.clone(), order.keys.clone()))
			.collect()
	});
	cx.simulate_keystrokes("escape");
	orders
}

#[gpui::test]
fn only_what_can_be_done_from_there_is_offered(cx: &mut TestAppContext) {
	let state = cx.update(|cx| {
		crate::prepare(cx);
		let (engine, _) = Engine::start(Data::default());
		cx.new(|cx| AppState::new(engine, cx))
	});
	state.update(cx, |state, cx| {
		state.apply(Update::World(world().into()), cx);
	});
	let (workspace, cx) =
		cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));

	let in_a_task = orders_from(Screen::Task(TaskId(2)), &workspace, cx);
	let keys = if cfg!(target_os = "macos") {
		"⌘T"
	} else {
		"Ctrl+T"
	};
	assert_eq!(in_a_task["astreo::ShowTerminal"].as_deref(), Some(keys));
	assert!(in_a_task.contains_key("astreo::ShowChanges"));
	// Its agent is not at work, and there is no comment that it does not have.
	assert!(!in_a_task.contains_key("astreo::StopAgent"));
	assert!(!in_a_task.contains_key("astreo::SendComments"));

	let at_home = orders_from(Screen::Home, &workspace, cx);
	// With no task, the one of the project where one would start.
	assert!(at_home.contains_key("astreo::ShowTerminal"));
	assert!(at_home.contains_key("astreo::ToggleSidebar"));
}

#[gpui::test]
fn a_setting_is_found_by_its_name_and_opens_its_page(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	let size = desk
		.cx
		.update(|_, cx| crate::text::settings::text_size(cx).to_owned());
	desk.cx.simulate_input(&size);
	assert_eq!(desk.shown()[0], format!("setting:Look:{size}"));
	desk.cx.simulate_keystrokes("enter");
	desk.state.read_with(desk.cx, |state, _| {
		assert_eq!(state.layer, Some(Layer::Settings(SettingsPage::Look)));
	});
}

#[gpui::test]
fn the_keys_beside_an_action_are_the_ones_the_person_chose(cx: &mut TestAppContext) {
	let mut desk = open(cx);
	let keys = |desk: &mut Desk| {
		desk.cx.update(|window, cx| {
			let orders = orders(desk.state.read(cx), None, window, cx);
			let sidebar = orders
				.into_iter()
				.find(|order| order.key == "astreo::ToggleSidebar");
			sidebar.and_then(|order| order.keys)
		})
	};
	let before = keys(&mut desk);
	let chosen = [("astreo::ToggleSidebar".to_owned(), "f6".to_owned())];
	desk.cx
		.update(|_, cx| crate::keys::follow(&chosen.into(), cx));
	assert_ne!(before.as_deref(), Some("F6"));
	assert_eq!(keys(&mut desk).as_deref(), Some("F6"));
}
