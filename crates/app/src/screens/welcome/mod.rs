//! The first time: what Astreo is, who writes the code and a look around.

use astreo_engine::{Command, Welcome};
use astreo_ui::ButtonKind;
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Subscription, Task, Window,
	div, prelude::*, px,
};

use crate::{
	AppState, Changed, Screen,
	actions::{
		Continue, GoBack, GoForward, NewTask, OpenSettings, Search, Skip, TOUR, ToggleSidebar,
		UndoClose, WELCOME,
	},
	chrome::{is_drawing, title_bar, window_buttons},
	text::{devices as words, welcome as text},
};
use devices::AddDevice;
use intro::{Begin, Intro};
use own_agents::Permission;
use steps::Place;
use tour::{Seen, Tour};

mod constellation;
pub mod devices;
mod intro;
mod motion;
mod own_agents;
mod steps;
mod tour;
mod writers;

pub struct WelcomeScreen {
	state: Entity<AppState>,
	page: Page,
	/// The line just copied, while its button says so.
	copied: Option<&'static str>,
	forgets: Task<()>,
	looks: Task<()>,
	focus: FocusHandle,
	_subscriptions: [Subscription; 3],
}

/// What of it is in sight.
enum Page {
	Intro(Entity<Intro>, #[expect(dead_code)] Subscription),
	Writers,
	OwnAgents(Permission),
	Devices(Entity<AddDevice>, #[expect(dead_code)] Subscription),
	Tour(Entity<Tour>, #[expect(dead_code)] Subscription),
}

impl WelcomeScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				if matches!(event, Changed::Writers | Changed::Agents) {
					this.skip_what_is_not_there(window, cx);
					cx.notify();
				}
			}),
			cx.observe_window_activation(window, |this, window, cx| {
				if window.is_window_active() && matches!(this.page, Page::Writers) {
					this.state.read(cx).send(Command::FindWriters);
				}
			}),
			// The button that was pressed may be gone, and Enter still has to go on.
			cx.on_focus_lost(window, |this, window, cx| {
				if this.state.read(cx).screen == Screen::Welcome {
					this.focus.focus(window, cx);
				}
			}),
		];
		if !is_drawing(cx) {
			// It takes a moment, so it is known by the time the person gets to it.
			state.read(cx).send(Command::FindWriters);
		}
		let step = state.read(cx).settings.welcome;
		let mut this = Self {
			state,
			page: Page::Writers,
			copied: None,
			forgets: Task::ready(()),
			looks: Task::ready(()),
			focus: cx.focus_handle(),
			_subscriptions: subscriptions,
		};
		this.show(step, window, cx);
		this
	}

	/// Shows a step without keeping that the person got there.
	pub(crate) fn show(&mut self, step: Welcome, window: &mut Window, cx: &mut Context<Self>) {
		self.looks = Task::ready(());
		self.page = match step {
			Welcome::Intro => {
				let intro = cx.new(|cx| Intro::new(window, cx));
				let begin = cx.subscribe_in(&intro, window, |this, _, _: &Begin, window, cx| {
					this.go_on(window, cx);
				});
				Page::Intro(intro, begin)
			}
			Welcome::Writers => {
				self.keep_looking(window, cx);
				Page::Writers
			}
			Welcome::OwnAgents => Page::OwnAgents(Permission::default()),
			Welcome::Devices => {
				let devices = cx.new(|cx| AddDevice::new(self.state.clone(), cx));
				self.page = self.devices_page(devices, cx);
				self.focus.focus(window, cx);
				return cx.notify();
			}
			Welcome::Tour => {
				let tour = cx.new(|cx| Tour::new(&self.state, window, cx));
				let seen = cx.subscribe(&tour, |this, _, _: &Seen, cx| this.leave(cx));
				Page::Tour(tour, seen)
			}
			Welcome::Done => {
				self.leave(cx);
				return;
			}
		};
		// What had the keyboard may be gone.
		self.focus.focus(window, cx);
		cx.notify();
	}

	/// Shows the step of the devices when one has just come, as it was drawn.
	#[cfg(feature = "sample")]
	pub(crate) fn show_joined(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let devices = cx.new(|cx| AddDevice::new(self.state.clone(), cx).drawn());
		self.page = self.devices_page(devices, cx);
		self.focus.focus(window, cx);
		cx.notify();
	}

	fn devices_page(&self, devices: Entity<AddDevice>, cx: &mut Context<Self>) -> Page {
		// The button at the foot is another when one has come.
		let joined = cx.subscribe(&devices, |_, _, _: &devices::Joined, cx| cx.notify());
		Page::Devices(devices, joined)
	}

	/// Goes to the next step, and keeps it so that closing the app comes back there.
	fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let next = match &self.page {
			Page::Intro(..) => Welcome::Writers,
			Page::Writers if !self.sources(cx).is_empty() => Welcome::OwnAgents,
			Page::Writers | Page::OwnAgents(_) => Welcome::Devices,
			Page::Devices(..) => Welcome::Tour,
			Page::Tour(..) => Welcome::Done,
		};
		let state = self.state.read(cx);
		state.change_settings(|settings| settings.welcome = next);
		self.show(next, window, cx);
	}

	fn leave(&mut self, cx: &mut Context<Self>) {
		// The tour has a whole app behind, and this view stays for a while after nobody sees it.
		self.page = Page::Writers;
		self.state.update(cx, |state, cx| {
			state.change_settings(|settings| settings.welcome = Welcome::Done);
			state.open(Screen::Home, cx);
		});
	}

	/// The person may have been left at the specialists of an agent that is no longer there.
	fn skip_what_is_not_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if matches!(self.page, Page::OwnAgents(_)) && self.sources(cx).is_empty() {
			self.go_on(window, cx);
		}
	}

	fn permission(&mut self) -> Option<&mut Permission> {
		match &mut self.page {
			Page::OwnAgents(permission) => Some(permission),
			_ => None,
		}
	}

	/// Does what the main button of the page does.
	pub(crate) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		match &self.page {
			Page::Intro(intro, _) => intro.update(cx, |intro, cx| intro.begin(cx)),
			Page::Writers if self.can_write(cx) => self.go_on(window, cx),
			Page::Writers => {}
			Page::OwnAgents(permission) if self.has_brought(permission, cx) => {
				self.go_on(window, cx);
			}
			Page::OwnAgents(_) => self.bring_agents(cx),
			Page::Devices(devices, _) if devices.read(cx).any() => self.go_on(window, cx),
			Page::Devices(..) => {}
			Page::Tour(tour, _) => tour.update(cx, |tour, cx| tour.next(cx)),
		}
	}

	fn place(&self, at: usize, cx: &App) -> Place {
		let own_agents = usize::from(!self.sources(cx).is_empty());
		Place {
			at,
			of: 2 + own_agents,
		}
	}

	/// The last step that asks for something.
	fn devices(
		&self,
		devices: &Entity<AddDevice>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let (id, label, kind) = if devices.read(cx).any() {
			("go-on", text::go_on(cx), ButtonKind::Main)
		} else {
			("not-now", text::not_now(cx), ButtonKind::Flat)
		};
		let go_on = steps::step_button(id, label, kind)
			.on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx)));
		// It hangs from a fixed place, so what opens under the boxes does not move them.
		let top = (f32::from(window.viewport_size().height) / 2. - 240.).max(40.);
		let place = self.place(0, cx);
		let last = Place {
			at: place.of,
			..place
		};
		steps::step(
			Some(top),
			steps::question(words::add_device(cx), None, cx),
			devices.clone(),
			steps::foot(last, go_on, cx),
			cx,
		)
		.into_any_element()
	}
}

impl Focusable for WelcomeScreen {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for WelcomeScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let bar = (!is_drawing(cx)).then(|| {
			title_bar("welcome-bar", window, cx)
				.absolute()
				.top_0()
				.left_0()
				.right_0()
				.pl(px(12.))
				.child(window_buttons(cx))
		});
		let page: AnyElement = match &self.page {
			Page::Intro(intro, _) => intro.clone().into_any_element(),
			Page::Writers => self.writers(self.place(1, cx), cx),
			Page::OwnAgents(permission) => {
				self.own_agents(permission, self.place(2, cx), window, cx)
			}
			Page::Devices(devices, _) => self.devices(devices, window, cx),
			Page::Tour(tour, _) => tour.clone().into_any_element(),
		};
		let place = match self.page {
			Page::Tour(..) => format!("{WELCOME} {TOUR}"),
			_ => WELCOME.into(),
		};
		div()
			.key_context(place.as_str())
			.track_focus(&self.focus)
			.size_full()
			.relative()
			.on_action(cx.listener(|this, _: &Continue, window, cx| {
				if this.focus.is_focused(window) {
					this.enter(window, cx);
				} else {
					// What has the keyboard does its own.
					cx.propagate();
				}
			}))
			.on_action(cx.listener(|this, _: &GoForward, _, cx| {
				if let Page::Tour(tour, _) = &this.page {
					tour.update(cx, |tour, cx| tour.next(cx));
				}
			}))
			.on_action(cx.listener(|this, _: &GoBack, _, cx| {
				if let Page::Tour(tour, _) = &this.page {
					tour.update(cx, |tour, cx| tour.back(cx));
				}
			}))
			.on_action(cx.listener(|this, _: &Skip, _, cx| this.leave(cx)))
			// The rest of the app is not there yet.
			.on_action(|_: &NewTask, _, _| {})
			.on_action(|_: &Search, _, _| {})
			.on_action(|_: &OpenSettings, _, _| {})
			.on_action(|_: &ToggleSidebar, _, _| {})
			.on_action(|_: &UndoClose, _, _| {})
			.child(page)
			.children(bar)
	}
}

// Only a drawing does not look for the agents of the computer where this runs.
#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::{path::Path, time::Duration};

	use astreo_engine::{Engine, StoreError};
	use gpui::{Entity, TestAppContext, VisualTestContext};

	use super::*;
	use crate::{Workspace, boards::Drawing};

	/// Starts the app with what is kept in a folder, as when the person opens it.
	fn open<'a>(
		data: &Path,
		cx: &'a mut TestAppContext,
	) -> (Entity<Workspace>, &'a mut VisualTestContext) {
		// The one that was just closed may still be saving.
		let started = (0..400)
			.find_map(|_| match Engine::open(data) {
				Err(StoreError::InUse) => {
					std::thread::sleep(Duration::from_millis(5));
					None
				}
				started => Some(started.unwrap()),
			})
			.expect("the app that was closed let its data go");
		let state = cx.update(|cx| crate::start(started, cx));
		cx.add_window_view(|window, cx| Workspace::new(state, window, cx))
	}

	fn is_at(workspace: &Entity<Workspace>, step: Welcome, cx: &mut VisualTestContext) -> bool {
		for _ in 0..400 {
			cx.run_until_parked();
			let kept = workspace.read_with(cx, |workspace, cx| {
				workspace.state().read(cx).settings.welcome
			});
			if kept == step {
				return true;
			}
			std::thread::sleep(Duration::from_millis(5));
		}
		false
	}

	#[gpui::test]
	fn it_comes_back_to_where_it_was_until_it_is_seen(cx: &mut TestAppContext) {
		cx.executor().allow_parking();
		cx.update(|cx| {
			crate::prepare(cx);
			cx.set_global(Drawing);
			cx.set_reduce_motion(true);
		});
		let folder = tempfile::tempdir().unwrap();
		let data = folder.path().join("astreo.db");

		let (workspace, window) = open(&data, cx);
		let welcome = workspace.read_with(window, |it, _| it.welcome().unwrap());
		assert!(is_at(&workspace, Welcome::Intro, window));
		window.simulate_keystrokes("enter");
		assert!(is_at(&workspace, Welcome::Writers, window));
		window.simulate_keystrokes("enter");
		assert!(
			!welcome.read_with(window, |it, cx| it.can_write(cx)),
			"without an agent there is no going on"
		);
		assert!(is_at(&workspace, Welcome::Writers, window));
		drop((welcome, workspace));
		window.update(|window, _| window.remove_window());
		cx.run_until_parked();

		let (workspace, window) = open(&data, cx);
		assert!(is_at(&workspace, Welcome::Writers, window));
		let welcome = workspace.read_with(window, |it, _| it.welcome().unwrap());
		let state = workspace.read_with(window, |it, _| it.state().clone());
		window.update(|window, cx| {
			let writers = astreo_engine::sample::writers().into();
			state.update(cx, |state, cx| {
				state.apply(astreo_engine::Update::Writers(writers), cx);
			});
			welcome.update(cx, |it, cx| it.show(Welcome::Tour, window, cx));
		});
		for _ in 0..7 {
			window.simulate_keystrokes("right");
		}
		assert!(is_at(&workspace, Welcome::Done, window));
		assert_eq!(state.read_with(window, |it, _| it.screen), Screen::Home);
		drop((welcome, state, workspace));
		window.update(|window, _| window.remove_window());
		cx.run_until_parked();

		let (workspace, window) = open(&data, cx);
		let screen = workspace.read_with(window, |it, cx| it.state().read(cx).screen);
		assert_eq!(screen, Screen::Home);
	}
}
