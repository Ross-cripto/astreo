//! The window: the column at the left, the screen the person is in and what goes over it.

use std::collections::HashMap;

use astreo_engine::{Command, Settings, TaskId};
use astreo_ui::{ActiveTheme, TextExt};
use gpui::{
	AnyView, App, Bounds, Context, Entity, ExternalPaths, FocusHandle, Focusable, KeyDownEvent,
	Keystroke, Modifiers, MouseButton, Render, Role, StyleRefinement, Subscription,
	TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, black, div, point,
	prelude::*, px, size,
};

use crate::{
	AppState, Changed, Screen,
	actions::{
		About, AddProject, Bring, ChooseBackground, CloseLayer, LAYER, NewTask, OpenSettings,
		Search, ShowNotices, ShowTerminal, ToggleSidebar, UndoClose, UseComputer,
	},
	backgrounds::{self, BackgroundMenu, walk},
	keys, motion, place,
	screens::task::PanelView,
	screens::{
		self,
		bots::{chat::BotScreen, sidebar::BotsSidebar},
		home::HomeScreen,
		project::{code::CodeScreen, harness::HarnessScreen, tasks::ProjectTasksScreen},
		settings::SettingsView,
		task::TaskScreen,
		welcome::WelcomeScreen,
	},
	sidebar::Sidebar,
	state::{Layer, ProjectPage, SettingsPage, Side},
	text, window as system_window,
};

pub struct Workspace {
	state: Entity<AppState>,
	sidebar: Entity<Sidebar>,
	bots_sidebar: Entity<BotsSidebar>,
	/// Every screen opened since the app started, so each keeps its place and what was being written.
	screens: HashMap<Screen, AnyView>,
	layer: Option<OpenLayer>,
	background_menu: Option<OpenLayer>,
	focus: FocusHandle,
	/// The engine has not told what there is, so nobody knows where the keyboard goes.
	waits: bool,
	only_seen: bool,
	_subscriptions: [Subscription; 4],
}

struct OpenLayer {
	view: AnyView,
	focus: FocusHandle,
	/// Where the keyboard goes back to when the layer closes.
	before: Option<FocusHandle>,
}

impl Workspace {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::Screen => {
					this.prepare_screen(window, cx);
					backgrounds::dress(&this.state, cx);
					cx.notify();
				}
				Changed::Layer => this.change_layer(window, cx),
				Changed::Layout => {
					backgrounds::dress(&this.state, cx);
					cx.notify();
				}
				Changed::Background => this.change_background(window, cx),
				Changed::World => {
					this.forget_closed(cx);
					if this.waits && this.state.read(cx).is_ready() {
						this.waits = false;
						this.focus_screen(window, cx);
					}
				}
				Changed::Settings => this.follow_settings(window, cx),
				_ => {}
			}),
			cx.observe_window_appearance(window, |this, window, cx| {
				astreo_ui::system_appearance_changed(window, cx);
				this.develop_background(cx);
			}),
			// A folder may have been moved or deleted while the person was in another app.
			cx.observe_window_activation(window, |this, window, cx| {
				if window.is_window_active() {
					let state = this.state.read(cx);
					state.send(Command::CheckFolders);
					state.send(Command::LookAtComputer);
					motion::follow(state.settings.motion, cx);
				}
			}),
			// What had the keyboard is gone, like a row that led somewhere else. Without this no key
			// would do anything until the next click.
			cx.on_focus_lost(window, |this, window, cx| {
				let near = window.focus_lost_restore_target(cx);
				near.unwrap_or(this.focus.clone()).focus(window, cx);
			}),
		];
		astreo_ui::system_appearance_changed(window, cx);
		let focus = cx.focus_handle();
		focus.focus(window, cx);
		let mut this = Self {
			sidebar: cx.new(|cx| Sidebar::new(state.clone(), window, cx)),
			bots_sidebar: cx.new(|cx| BotsSidebar::new(state.clone(), cx)),
			screens: HashMap::new(),
			layer: None,
			background_menu: None,
			state,
			focus,
			waits: true,
			only_seen: false,
			_subscriptions: subscriptions,
		};
		// They may have arrived before there was a window.
		if *this.state.read(cx).settings != Settings::default() {
			this.follow_settings(window, cx);
		}
		backgrounds::dress(&this.state, cx);
		this.prepare_screen(window, cx);
		place::watch(window, cx);
		system_window::keep_open(window, cx);
		this
	}

	/// Somebody else has the keyboard, and what opens here does not take it.
	pub fn only_seen(mut self) -> Self {
		self.only_seen = true;
		self
	}

	pub fn state(&self) -> &Entity<AppState> {
		&self.state
	}

	pub fn sidebar(&self) -> &Entity<Sidebar> {
		&self.sidebar
	}

	/// The view of a screen that is or was open.
	pub fn screen<V: 'static>(&self, screen: Screen) -> Option<Entity<V>> {
		self.screens.get(&screen)?.clone().downcast().ok()
	}

	pub fn task(&self, task: TaskId) -> Option<Entity<TaskScreen>> {
		self.screen(Screen::Task(task))
	}

	pub fn welcome(&self) -> Option<Entity<WelcomeScreen>> {
		self.screen(Screen::Welcome)
	}

	/// The view of what is over the screen.
	pub fn layer<V: 'static>(&self) -> Option<Entity<V>> {
		self.layer.as_ref()?.view.clone().downcast().ok()
	}

	fn prepare_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let screen = self.state.read(cx).screen;
		if !self.screens.contains_key(&screen) {
			let view = screens::build(screen, &self.state, window, cx);
			self.screens.insert(screen, view);
		}
		self.focus_screen(window, cx);
	}

	fn focus_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let screen = self.state.read(cx).screen;
		let world = &self.state.read(cx).world;
		// Where a screen has one place to write, the person can write at once.
		let writes = match screen {
			Screen::Task(id) => self.task(id).map(|task| task.focus_handle(cx)),
			Screen::Bot(_) => {
				let bot = self.screen::<BotScreen>(screen);
				bot.map(|bot| bot.focus_handle(cx))
			}
			Screen::Home if !world.projects.is_empty() => self
				.screen::<HomeScreen>(screen)
				.map(|home| home.focus_handle(cx)),
			Screen::Project(_, ProjectPage::Tasks) => self
				.screen::<ProjectTasksScreen>(screen)
				.map(|tasks| tasks.focus_handle(cx)),
			Screen::Project(_, ProjectPage::Code) => self
				.screen::<CodeScreen>(screen)
				.map(|code| code.focus_handle(cx)),
			Screen::Project(_, ProjectPage::Harness) => self
				.screen::<HarnessScreen>(screen)
				.and_then(|harness| harness.read(cx).writer(cx)),
			Screen::Welcome => self.welcome().map(|welcome| welcome.focus_handle(cx)),
			_ => None,
		};
		if self.layer.is_none() && !self.only_seen {
			writes.unwrap_or(self.focus.clone()).focus(window, cx);
		}
	}

	/// The terminal of the task in sight, or else the one of the project. Inside a task, it has
	/// already been taken there.
	fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let task = match state.screen {
			Screen::Task(id) => Some(id),
			Screen::Tasks => state.board.side.in_focus(),
			_ => None,
		};
		if let Some(id) = task {
			self.open(Screen::Task(id), cx);
			// Its screen is made once it is known to be the one.
			let this = cx.weak_entity();
			window.defer(cx, move |window, cx| {
				this.update(cx, |this, cx| {
					if let Some(task) = this.task(id) {
						task.update(cx, |task, cx| task.show(PanelView::Terminal, window, cx));
					}
				})
				.ok();
			});
		} else if let Some(project) = state.project_for_terminal() {
			self.toggle_layer(Layer::ProjectTerminal(project), cx);
		}
	}

	/// The keys of «@» pressed outside a writer: the keyboard goes to the one of the screen, which
	/// then takes them.
	fn bring_to_writer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let before = window.focused(cx);
		self.focus_screen(window, cx);
		// Where the screen has no writer nothing moves, and it ends here.
		if window.focused(cx) != before {
			window.dispatch_action(Box::new(Bring), cx);
		}
	}

	/// Tab goes around what can be pressed, unless what has the keyboard keeps that key for itself.
	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let Keystroke { key, modifiers, .. } = &event.keystroke;
		if key != "tab" {
			return;
		}
		if let Some(layer) = &self.layer {
			if !modifiers.modified() || *modifiers == Modifiers::shift() {
				walk(&layer.focus, event, window, cx);
			}
			return;
		}
		if *modifiers == Modifiers::shift() {
			window.focus_prev(cx);
		} else if !modifiers.modified() {
			window.focus_next(cx);
		} else {
			return;
		}
		// Or the field that had the keyboard would write it.
		cx.stop_propagation();
	}

	fn change_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		// From a page of the settings to another, the dialog stays.
		if let Some(Layer::Settings(page)) = self.state.read(cx).layer
			&& let Some(settings) = self.layer::<SettingsView>()
		{
			settings.update(cx, |settings, cx| settings.show(page, window, cx));
			return;
		}
		let before = match self.layer.take() {
			Some(layer) => layer.before,
			None => window.focused(cx),
		};
		match self.state.read(cx).layer {
			Some(layer) => {
				let (view, focus) = screens::build_layer(layer, &self.state, window, cx);
				focus.focus(window, cx);
				self.layer = Some(OpenLayer {
					view,
					focus,
					before,
				});
			}
			None => before.unwrap_or(self.focus.clone()).focus(window, cx),
		}
		cx.notify();
	}

	fn follow_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let settings = self.state.read(cx).settings.clone();
		let appearance = match settings.appearance {
			astreo_engine::Appearance::System => astreo_ui::Appearance::System,
			astreo_engine::Appearance::Dark => astreo_ui::Appearance::Dark,
			astreo_engine::Appearance::Light => astreo_ui::Appearance::Light,
		};
		astreo_ui::set_appearance(appearance, window, cx);
		text::set_language(settings.language.into(), cx);
		astreo_ui::set_text_size(settings.text_size, window);
		astreo_ui::set_code_look(settings.code_font.as_deref(), settings.code_size, cx);
		motion::follow(settings.motion, cx);
		keys::follow(&settings.keys, cx);
		self.develop_background(cx);
	}

	fn develop_background(&mut self, cx: &mut Context<Self>) {
		let dark = cx.theme().is_dark;
		self.state
			.update(cx, |state, cx| state.develop_background(dark, cx));
	}

	fn change_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		backgrounds::dress(&self.state, cx);
		let choosing = self.state.read(cx).behind.is_choosing();
		if choosing && self.background_menu.is_none() {
			let before = window.focused(cx);
			let menu = cx.new(|cx| BackgroundMenu::new(self.state.clone(), window, cx));
			let focus = menu.focus_handle(cx);
			focus.focus(window, cx);
			self.background_menu = Some(OpenLayer {
				view: menu.into(),
				focus,
				before,
			});
		} else if !choosing && let Some(menu) = self.background_menu.take() {
			menu.before.unwrap_or(self.focus.clone()).focus(window, cx);
		}
		cx.notify();
	}

	fn forget_closed(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		// What was closed can still come back, with what was being written in it.
		self.screens
			.retain(|screen, _| state.may_come_back(*screen));
	}

	fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		self.state.update(cx, |state, cx| {
			state.show_layer(None, cx);
			state.show_side(Side::Projects, cx);
			state.open(screen, cx);
		});
	}

	/// The same key that opens something over the screen closes it.
	fn toggle_layer(&mut self, layer: Layer, cx: &mut Context<Self>) {
		self.state.update(cx, |state, cx| {
			let same = state.layer.is_some_and(|open| {
				std::mem::discriminant(&open) == std::mem::discriminant(&layer)
			});
			state.show_layer((!same).then_some(layer), cx);
		});
	}
}

impl Render for Workspace {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let fill = StyleRefinement::default().size_full();
		let state = self.state.read(cx);
		let screen = self.screens.get(&state.screen).cloned();
		let at_home = state.screen == Screen::Home;
		let sidebar: AnyView = match state.side {
			Side::Projects => self.sidebar.clone().into(),
			Side::Bots => self.bots_sidebar.clone().into(),
		};
		let sidebar = (state.sidebar_open && state.screen != Screen::Welcome).then(|| {
			div()
				.flex_none()
				.w(px(256.))
				.h_full()
				.child(sidebar.cached(fill.clone()))
		});
		let background_menu = self.background_menu.as_ref().map(|menu| {
			let left = if sidebar.is_some() { 262. } else { 6. };
			div()
				.absolute()
				.left(px(left))
				.bottom(px(12.))
				.child(menu.view.clone())
		});
		let layer = self.layer.as_ref().map(|layer| {
			div()
				.id("layer")
				.key_context(LAYER)
				.absolute()
				.inset_0()
				.flex()
				.items_center()
				.justify_center()
				.bg(black().opacity(0.55))
				.occlude()
				.on_click(cx.listener(|this, _, _, cx| {
					this.state
						.update(cx, |state, cx| state.show_layer(None, cx));
				}))
				.on_action(cx.listener(|this, _: &CloseLayer, _, cx| {
					this.state
						.update(cx, |state, cx| state.show_layer(None, cx));
				}))
				.child(
					// A click inside is for what is there, and not to leave.
					div()
						.id("layer-content")
						.role(Role::Group)
						.aria_modal(true)
						.on_click(|_, _, cx| cx.stop_propagation())
						.child(layer.view.clone()),
				)
		});
		div()
			.id("workspace")
			.track_focus(&self.focus)
			.relative()
			.size_full()
			.flex()
			.bg(theme.page)
			.text_color(theme.text_1)
			.sans()
			.type_size(13., 16.)
			.on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
				this.state.update(cx, |state, cx| state.toggle_sidebar(cx));
			}))
			.on_action(cx.listener(|this, _: &AddProject, _, cx| {
				this.state.update(cx, |state, cx| state.choose_project(cx));
			}))
			.on_action(cx.listener(|this, _: &About, _, cx| {
				this.toggle_layer(Layer::About, cx);
			}))
			.on_action(cx.listener(|this, _: &UseComputer, _, cx| {
				this.toggle_layer(Layer::Join, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowNotices, _, cx| {
				this.state
					.update(cx, |state, cx| state.show_layer(Some(Layer::Notices), cx));
			}))
			.on_action(cx.listener(|this, _: &UndoClose, _, cx| {
				this.state.update(cx, |state, cx| state.undo_close(cx));
			}))
			.on_action(cx.listener(|this, _: &NewTask, _, cx| this.open(Screen::Home, cx)))
			.on_action(cx.listener(|this, _: &Search, _, cx| {
				this.toggle_layer(Layer::Search, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowTerminal, window, cx| {
				this.show_terminal(window, cx);
			}))
			.on_action(cx.listener(|this, _: &Bring, window, cx| {
				this.bring_to_writer(window, cx);
			}))
			.on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
				this.toggle_layer(Layer::Settings(SettingsPage::default()), cx);
			}))
			.on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
				let paths = dropped.paths().to_vec();
				this.state
					.update(cx, |state, cx| state.add_dropped(paths, cx));
			}))
			.on_key_down(cx.listener(Self::key_down))
			.on_action(cx.listener(|this, _: &ChooseBackground, _, cx| {
				this.state.update(cx, |state, cx| {
					if state.screen == Screen::Welcome {
						return;
					}
					let choosing = !state.behind.is_choosing();
					state.open(Screen::Home, cx);
					state.show_background_menu(choosing, cx);
				});
			}))
			.children(backgrounds::behind(&self.state, cx))
			.children(sidebar)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.h_full()
					.when(at_home, |home| {
						home.on_mouse_down(
							MouseButton::Right,
							cx.listener(|this, _, _, cx| {
								this.state
									.update(cx, |state, cx| state.show_background_menu(true, cx));
							}),
						)
					})
					.children(screen.map(|screen| screen.cached(fill))),
			)
			.children(background_menu)
			.children(layer)
			.child(
				div()
					.invisible()
					.drag_over::<ExternalPaths>(|over, _, _, _| over.visible())
					.absolute()
					.inset_0()
					.border_2()
					.border_color(theme.accent)
					.bg(theme.accent_soft),
			)
	}
}

pub fn window_options(cx: &App) -> WindowOptions {
	WindowOptions {
		window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
			None,
			size(px(1440.), px(900.)),
			cx,
		))),
		window_min_size: Some(size(px(960.), px(600.))),
		titlebar: Some(TitlebarOptions {
			title: Some("Astreo".into()),
			appears_transparent: true,
			traffic_light_position: Some(point(px(13.), px(13.))),
		}),
		app_owns_titlebar_drag: true,
		app_id: Some("astreo".into()),
		window_decorations: Some(WindowDecorations::Client),
		..Default::default()
	}
}

#[cfg(test)]
mod tests {
	use crate::testing::until;
	use std::time::SystemTime;

	use astreo_engine::{Engine, sample};
	use gpui::TestAppContext;

	use super::*;

	#[gpui::test]
	fn tab_stays_in_what_is_over_the_screen_and_escape_goes_back(cx: &mut TestAppContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			let started = Engine::start(sample::data(SystemTime::now()));
			crate::start(started, cx)
		});
		let (workspace, cx) =
			cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));
		until(cx, "the world", |cx| {
			state.read_with(cx, |state, _| state.is_ready())
		});
		cx.run_until_parked();
		let before = cx
			.update(|window, cx| window.focused(cx))
			.expect("the composer");
		for layer in [
			Layer::About,
			Layer::Notices,
			Layer::Search,
			Layer::Settings(SettingsPage::General),
		] {
			state.update(cx, |state, cx| state.show_layer(Some(layer), cx));
			cx.run_until_parked();
			for key in ["tab", "tab", "shift-tab", "shift-tab", "shift-tab"] {
				cx.simulate_keystrokes(key);
				let is_in = workspace.update_in(cx, |workspace, window, cx| {
					let layer = workspace.layer.as_ref().expect("it is open");
					layer.focus.contains_focused(window, cx)
				});
				assert!(is_in, "{key} left {layer:?}");
			}
			cx.simulate_keystrokes("escape");
			assert!(workspace.read_with(cx, |workspace, _| workspace.layer.is_none()));
			let now = cx.update(|window, cx| window.focused(cx));
			assert_eq!(now.as_ref(), Some(&before), "{layer:?}");
		}
	}

	/// A window over the sample, once it has its world.
	fn window_over_the_sample(
		cx: &mut TestAppContext,
	) -> (
		Entity<AppState>,
		Entity<Workspace>,
		&mut gpui::VisualTestContext,
	) {
		cx.executor().allow_parking();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			let started = Engine::start(sample::data(SystemTime::now()));
			crate::start(started, cx)
		});
		let (workspace, cx) =
			cx.add_window_view(|window, cx| Workspace::new(state.clone(), window, cx));
		until(cx, "the world", |cx| {
			state.read_with(cx, |state, _| state.is_ready())
		});
		cx.run_until_parked();
		(state, workspace, cx)
	}

	#[gpui::test]
	fn with_no_task_in_sight_the_terminal_is_the_one_of_the_project(cx: &mut TestAppContext) {
		let (state, _, cx) = window_over_the_sample(cx);
		state.read_with(cx, |state, _| assert_eq!(state.screen, Screen::Home));
		cx.simulate_keystrokes("secondary-t");
		let project = state.read_with(cx, |state, _| state.project_for_terminal().unwrap());
		state.read_with(cx, |state, _| {
			assert_eq!(state.layer, Some(Layer::ProjectTerminal(project)));
		});
		cx.simulate_keystrokes("secondary-t");
		state.read_with(cx, |state, _| assert_eq!(state.layer, None));
	}

	/// What a screen reader is told of the window.
	fn told_to_a_reader(cx: &mut gpui::VisualTestContext) -> serde_json::Value {
		cx.run_until_parked();
		let tree = cx
			.update(|window, _| window.debug_a11y_tree_json())
			.expect("there is a tree");
		let mut tree: serde_json::Value = serde_json::from_str(&tree).expect("it is JSON");
		// The number of the frame and its hour.
		tree.as_object_mut().expect("an object").remove("frame");
		tree
	}

	#[gpui::test]
	fn a_screen_reader_keeps_what_is_not_drawn_again(cx: &mut TestAppContext) {
		let (_, workspace, cx) = window_over_the_sample(cx);
		cx.simulate_accessibility_activation();
		let whole = told_to_a_reader(cx);
		// Only the window is drawn again: the sidebar and the screen are kept as they were.
		for _ in 0..2 {
			workspace.update(cx, |_, cx| cx.notify());
			assert_eq!(told_to_a_reader(cx), whole);
		}
	}

	#[gpui::test]
	fn a_screen_reader_is_told_what_was_said_in_a_task(cx: &mut TestAppContext) {
		let (state, workspace, cx) = window_over_the_sample(cx);
		cx.simulate_accessibility_activation();
		state.update(cx, |state, cx| state.open(Screen::Task(sample::PDF), cx));
		until(cx, "the talk", |cx| {
			workspace.read_with(cx, |workspace, _| workspace.task(sample::PDF).is_some())
		});
		let tree = told_to_a_reader(cx).to_string();
		for told in [
			"Quiero descargar cada receta en PDF",
			"Cada receta tiene ya su botón",
			"Ready, with a question",
		] {
			assert!(tree.contains(told), "{told} isn't in {tree}");
		}
	}

	#[gpui::test]
	fn a_screen_reader_stays_in_what_is_over_the_page(cx: &mut TestAppContext) {
		let (state, _, cx) = window_over_the_sample(cx);
		cx.simulate_accessibility_activation();
		assert!(!told_to_a_reader(cx).to_string().contains(r#""modal":true"#));
		for layer in [
			Layer::Search,
			Layer::Notices,
			Layer::Settings(SettingsPage::default()),
		] {
			state.update(cx, |state, cx| state.show_layer(Some(layer), cx));
			assert!(told_to_a_reader(cx).to_string().contains(r#""modal":true"#));
		}
	}

	#[gpui::test]
	fn the_keys_chosen_to_bring_something_reach_the_writer_from_anywhere(cx: &mut TestAppContext) {
		let (_, workspace, cx) = window_over_the_sample(cx);
		let chosen = [("astreo::Bring".to_owned(), "secondary-shift-m".to_owned())];
		cx.update(|_, cx| crate::keys::follow(&chosen.into(), cx));
		let writer = cx
			.update(|window, cx| window.focused(cx))
			.expect("the composer");
		workspace.update_in(cx, |workspace, window, cx| {
			workspace.focus.clone().focus(window, cx);
		});
		cx.simulate_keystrokes("secondary-shift-m");
		cx.run_until_parked();
		let now = cx.update(|window, cx| window.focused(cx));
		assert_eq!(now.as_ref(), Some(&writer));
	}

	#[gpui::test]
	fn asked_to_open_a_pull_request_the_task_waits_with_its_button(cx: &mut TestAppContext) {
		let (state, workspace, cx) = window_over_the_sample(cx);
		state.update(cx, |state, cx| {
			state.to_send = Some(sample::PDF);
			state.open(Screen::Task(sample::PDF), cx);
		});
		until(cx, "the button", |cx| {
			state.read_with(cx, |state, _| state.to_send.is_none())
		});
		cx.run_until_parked();
		let writer = workspace.read_with(cx, |workspace, cx| {
			workspace.task(sample::PDF).unwrap().focus_handle(cx)
		});
		let now = cx.update(|window, cx| window.focused(cx));
		assert!(now.is_some_and(|now| now != writer));
	}
}
