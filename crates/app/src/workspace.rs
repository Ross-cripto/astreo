//! The window: the sidebar and the screen the person is in.

use std::collections::HashMap;

use astreo_engine::TaskId;
use astreo_ui::{ActiveTheme, TextExt};
use gpui::{
	AnyView, App, Bounds, Context, Entity, FocusHandle, Render, StyleRefinement, Subscription,
	TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, div, point,
	prelude::*, px, size,
};

use crate::{
	AppState, Changed, Screen,
	actions::{ToggleSidebar, UndoClose},
	screens::{empty::EmptyScreen, task::TaskScreen},
	sidebar::Sidebar,
};

pub struct Workspace {
	state: Entity<AppState>,
	sidebar: Entity<Sidebar>,
	empty: Entity<EmptyScreen>,
	/// Every task opened since the app started, so each keeps its place and what was being written.
	tasks: HashMap<TaskId, Entity<TaskScreen>>,
	focus: FocusHandle,
	_subscriptions: [Subscription; 2],
}

impl Workspace {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| match event {
				Changed::Screen => {
					this.prepare_screen(window, cx);
					cx.notify();
				}
				Changed::Layout => cx.notify(),
				Changed::World => this.forget_closed(cx),
				_ => {}
			}),
			cx.observe_window_appearance(window, |_, window, cx| {
				astreo_ui::system_appearance_changed(window, cx);
			}),
		];
		astreo_ui::system_appearance_changed(window, cx);
		let focus = cx.focus_handle();
		focus.focus(window, cx);
		let mut this = Self {
			sidebar: cx.new(|cx| Sidebar::new(state.clone(), cx)),
			empty: cx.new(|_| EmptyScreen::new(state.clone())),
			tasks: HashMap::new(),
			state,
			focus,
			_subscriptions: subscriptions,
		};
		this.prepare_screen(window, cx);
		this
	}

	pub fn state(&self) -> &Entity<AppState> {
		&self.state
	}

	pub fn sidebar(&self) -> &Entity<Sidebar> {
		&self.sidebar
	}

	pub fn task(&self, task: TaskId) -> Option<&Entity<TaskScreen>> {
		self.tasks.get(&task)
	}

	fn prepare_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if let Screen::Task(task) = self.state.read(cx).screen {
			let state = &self.state;
			self.tasks
				.entry(task)
				.or_insert_with(|| cx.new(|cx| TaskScreen::new(task, state.clone(), window, cx)));
		}
	}

	fn forget_closed(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		// A closed task can still come back, with what was being written in it.
		let closed = state.closed.as_ref().map(|task| task.id);
		self.tasks
			.retain(|id, _| state.world.task(*id).is_some() || closed == Some(*id));
	}

	fn screen(&self, cx: &App) -> AnyView {
		match self.state.read(cx).screen {
			Screen::Empty => self.empty.clone().into(),
			Screen::Task(task) => match self.tasks.get(&task) {
				Some(screen) => screen.clone().into(),
				None => self.empty.clone().into(),
			},
		}
	}
}

impl Render for Workspace {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let fill = StyleRefinement::default().size_full();
		let sidebar = self.state.read(cx).sidebar_open.then(|| {
			div()
				.flex_none()
				.w(px(256.))
				.h_full()
				.child(self.sidebar.clone().cached(fill.clone()))
		});
		div()
			.id("workspace")
			.track_focus(&self.focus)
			.size_full()
			.flex()
			.bg(theme.page)
			.text_color(theme.text_1)
			.sans()
			.type_size(13., 16.)
			.on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
				this.state.update(cx, |state, cx| state.toggle_sidebar(cx));
			}))
			.on_action(cx.listener(|this, _: &UndoClose, _, cx| {
				this.state.update(cx, |state, cx| state.undo_close(cx));
			}))
			.children(sidebar)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.h_full()
					.child(self.screen(cx).cached(fill)),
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
