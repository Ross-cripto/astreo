use crate::testing::PATIENCE;
use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, Instant, SystemTime},
};

use astreo_engine::{
	Bot, BotId, BotShape, BotState, Data, Engine, Failure, Harnesses, Look, Origin, Permissions,
	Project, ProjectId, Update, World, plan::Delicate,
};
use async_channel::Receiver;
use gpui::{
	App, AppContext as _, Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, px,
	size,
};

use super::SettingsView;
use crate::{
	AppState, Screen, Workspace,
	state::{Layer, ProjectPage, SettingsPage},
};

struct Desk<'a> {
	state: Entity<AppState>,
	engine: Engine,
	updates: Receiver<Update>,
	cx: &'a mut VisualTestContext,
}

fn world() -> World {
	World {
		projects: vec![Arc::new(Project {
			id: ProjectId(1),
			name: "shop".into(),
			path: "/nowhere/shop".into(),
			look: Look::ALL[0],
			origin: Origin::Own,
			missing: false,
			git: true,
			tasks: Vec::new(),
		})],
		bots: vec![Arc::new(Bot {
			id: BotId(1),
			name: "Helper".into(),
			purpose: String::new(),
			shape: BotShape::Ball,
			color: 0x7c_6c_f0,
			state: BotState::Calm,
			last: String::new(),
			changed_at: SystemTime::now(),
			pinned: true,
		})],
		..World::default()
	}
}

fn open(page: SettingsPage, cx: &mut TestAppContext) -> Desk<'_> {
	open_with(page, Harnesses::default(), cx)
}

fn open_with(page: SettingsPage, harnesses: Harnesses, cx: &mut TestAppContext) -> Desk<'_> {
	cx.update(crate::prepare);
	let data = Data {
		world: world(),
		harnesses,
		..Data::default()
	};
	let (engine, updates) = Engine::start(data);
	let state = cx.new(|cx| AppState::new(engine.clone(), cx));
	let (_, cx) = {
		let state = state.clone();
		cx.add_window_view(|window, cx| Workspace::new(state, window, cx))
	};
	cx.update(|window, _| window.activate_window());
	let mut desk = Desk {
		state,
		engine,
		updates,
		cx,
	};
	desk.hear();
	desk.state.update(desk.cx, |state, cx| {
		state.show_layer(Some(Layer::Settings(page)), cx);
	});
	desk.cx.run_until_parked();
	desk
}

impl Desk<'_> {
	/// What the engine tells of all that it was asked until now: it does one thing after another, and
	/// what it is given at the end comes back after the rest.
	fn hear(&mut self) {
		self.engine.tell_failure(Failure::OnlyThere);
		let start = Instant::now();
		loop {
			match self.updates.try_recv() {
				Ok(Update::Failed(Failure::OnlyThere)) => break,
				Ok(update) => (self.state).update(self.cx, |state, cx| state.apply(update, cx)),
				Err(_) => {
					assert!(start.elapsed() < PATIENCE, "the engine does not answer");
					std::thread::sleep(Duration::from_millis(1));
				}
			}
		}
		self.cx.run_until_parked();
	}

	fn press(&mut self, keys: &'static str) {
		for key in keys.split(' ') {
			self.cx.simulate_keystrokes(key);
			// What has the keyboard is clicked when the key is let go.
			let keystroke = Keystroke::parse(key).expect("it is a key");
			self.cx.simulate_event(KeyUpEvent { keystroke });
		}
		self.hear();
	}

	fn permissions(&mut self) -> Permissions {
		self.state
			.read_with(self.cx, |state, _| state.settings.permissions.clone())
	}

	/// Leaves the keyboard in the first thing of the page, after the menu.
	fn enter_the_page(&mut self) {
		let menu = self.cx.update(|window, _| window.viewport_size().width) / 2.;
		for _ in 0..40 {
			self.press("tab");
			let place = self.cx.update(|window, _| window.focused_bounds());
			if place.is_some_and(|place| place.right() > menu) {
				return;
			}
		}
		panic!("the keyboard does not get to the page");
	}
}

#[gpui::test]
fn each_permission_changes_with_the_keyboard(cx: &mut TestAppContext) {
	let mut desk = open(SettingsPage::Permissions, cx);
	let mut wanted = Permissions::default();
	desk.enter_the_page();
	for delicate in [
		Delicate::Data,
		Delicate::Payments,
		Delicate::SignIn,
		Delicate::Library,
	] {
		desk.press("space");
		wanted.ask_for(delicate, false);
		assert_eq!(desk.permissions(), wanted);
		desk.press("tab");
	}
	desk.press("end backspace backspace 2 5 tab");
	wanted.files = 25;
	assert_eq!(desk.permissions(), wanted);
	let rest: [fn(&mut Permissions) -> &mut bool; 4] = [
		|it| &mut it.many_files,
		|it| &mut it.opens_pull,
		|it| &mut it.starts_web,
		|it| &mut it.searches,
	];
	for pick in rest {
		desk.press("space tab");
		let on = pick(&mut wanted);
		*on = !*on;
		assert_eq!(desk.permissions(), wanted);
	}
}

#[gpui::test]
fn a_project_changes_its_own_and_not_the_ones_of_all(cx: &mut TestAppContext) {
	let mut desk = open(SettingsPage::General, cx);
	let project = desk
		.state
		.read_with(desk.cx, |it, _| it.world.projects[0].id);
	desk.state
		.update(desk.cx, |state, cx| state.open_permissions(project, cx));
	desk.cx.run_until_parked();
	desk.enter_the_page();
	// The first thing is the way back to all.
	desk.press("tab space");
	let of = |desk: &mut Desk, project| {
		desk.state
			.read_with(desk.cx, |state, _| state.permissions(project))
	};
	assert!(!of(&mut desk, Some(project)).asks_for(Delicate::Data));
	assert_eq!(of(&mut desk, None), Permissions::default());

	desk.press("shift-tab enter");
	desk.enter_the_page();
	desk.press("space");
	assert!(!of(&mut desk, None).asks_for(Delicate::Data));
	desk.state.read_with(desk.cx, |state, _| {
		assert_eq!(state.permissions_of, None);
	});
}

#[gpui::test]
fn a_host_of_a_project_is_taken_away_and_comes_back(cx: &mut TestAppContext) {
	let (project, host) = (ProjectId(1), "docs.example.com".to_owned());
	let mut harnesses = Harnesses::default();
	harnesses.hosts = HashMap::from([(project, Ok([host.clone()].into()))]);
	let mut desk = open_with(SettingsPage::General, harnesses, cx);
	desk.state
		.update(desk.cx, |state, cx| state.open_permissions(project, cx));
	desk.cx.run_until_parked();
	desk.enter_the_page();
	// It is what comes after all that there is for the others.
	desk.press("tab tab tab tab tab tab tab tab tab tab space");
	let of = |desk: &mut Desk| {
		desk.state.read_with(desk.cx, |state, _| {
			let hosts = state.harnesses.hosts_of(project).cloned();
			(
				hosts.collect::<Vec<_>>(),
				state.harnesses.closed_host.clone(),
			)
		})
	};
	assert_eq!(of(&mut desk), (vec![], Some((project, host.clone()))));
	desk.press(if cfg!(target_os = "macos") {
		"cmd-z"
	} else {
		"ctrl-z"
	});
	assert_eq!(of(&mut desk), (vec![host], None));
}

#[gpui::test]
fn what_is_not_a_number_of_files_changes_nothing(cx: &mut TestAppContext) {
	let mut desk = open(SettingsPage::Permissions, cx);
	desk.enter_the_page();
	desk.press("tab tab tab tab");
	for wrong in ["end backspace backspace 0 enter", "backspace tab"] {
		desk.press(wrong);
		assert_eq!(desk.permissions(), Permissions::default());
	}
	desk.press("shift-tab 7 enter");
	assert_eq!(desk.permissions().files, 7);
}

#[gpui::test]
fn what_is_said_in_the_harness_goes_on_with_the_first_bot(cx: &mut TestAppContext) {
	let mut desk = open(SettingsPage::Harness, cx);
	desk.enter_the_page();
	// After the only project.
	desk.press("tab enter");
	desk.state.read_with(desk.cx, |state, _| {
		assert!(state.layer.is_some(), "there is nothing to send");
	});
	desk.cx.simulate_input("No new libraries");
	desk.press("enter");
	desk.state.read_with(desk.cx, |state, _| {
		assert_eq!((state.screen, state.layer), (Screen::Bot(BotId(1)), None));
	});
}

#[gpui::test]
fn a_project_opens_its_own_harness(cx: &mut TestAppContext) {
	let mut desk = open(SettingsPage::Harness, cx);
	desk.enter_the_page();
	desk.press("enter");
	desk.state.read_with(desk.cx, |state, _| {
		let harness = Screen::Project(ProjectId(1), ProjectPage::Harness);
		assert_eq!((state.screen, state.layer), (harness, None));
	});
}

#[gpui::test]
fn a_setting_that_is_found_comes_into_sight(cx: &mut TestAppContext) {
	cx.update(crate::prepare);
	let (engine, _) = Engine::start(Data::default());
	let state = cx.new(|cx| AppState::new(engine, cx));
	let (view, cx) = cx
		.add_window_view(|window, cx| SettingsView::new(SettingsPage::General, state, window, cx));
	cx.simulate_resize(size(px(1200.), px(240.)));
	cx.run_until_parked();
	let scrolled = |view: &SettingsView, _: &App| -view.scroll.offset().y;
	assert_eq!(view.read_with(cx, scrolled), px(0.));
	view.update_in(cx, |view, window, cx| {
		view.find
			.update(cx, |find, cx| find.set_text("language", window, cx));
		view.open_found(window, cx);
	});
	cx.run_until_parked();
	assert!(view.read_with(cx, scrolled) > px(0.));
}
