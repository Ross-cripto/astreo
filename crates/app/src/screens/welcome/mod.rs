//! The first time: what Astreo is, who writes the code and a look around.

use astreo_engine::{Command, Welcome};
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
};
use intro::{Begin, Intro};
use own_agents::Permission;
use steps::Place;
use tour::{Seen, Tour};

mod constellation;
#[cfg(feature = "sample")]
mod devices;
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
	_subscriptions: [Subscription; 2],
}

/// What of it is in sight.
enum Page {
	Intro(Entity<Intro>, #[expect(dead_code)] Subscription),
	Writers,
	OwnAgents(Permission),
	#[cfg(feature = "sample")]
	Devices(Entity<devices::Devices>, #[expect(dead_code)] Subscription),
	Tour(Entity<Tour>, #[expect(dead_code)] Subscription),
}

impl WelcomeScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, |this, _, event, window, cx| {
				if *event == Changed::Writers {
					this.skip_what_is_not_there(window, cx);
					cx.notify();
				}
			}),
			cx.observe_window_activation(window, |this, window, cx| {
				if window.is_window_active() && matches!(this.page, Page::Writers) {
					this.state.read(cx).send(Command::FindWriters);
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

	/// Shows the step of the devices, which no other leads to yet. With `mac`, one has just joined.
	#[cfg(feature = "sample")]
	pub(crate) fn show_devices(&mut self, mac: bool, window: &mut Window, cx: &mut Context<Self>) {
		let devices = cx.new(|_| devices::Devices::new(mac));
		let go_on = cx.subscribe_in(
			&devices,
			window,
			|this, _, _: &devices::GoOn, window, cx| this.go_on(window, cx),
		);
		self.page = Page::Devices(devices, go_on);
		self.focus.focus(window, cx);
		cx.notify();
	}

	/// Goes to the next step, and keeps it so that closing the app comes back there.
	fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let next = match &self.page {
			Page::Intro(..) => Welcome::Writers,
			Page::Writers if !self.sources(cx).is_empty() => Welcome::OwnAgents,
			Page::Writers | Page::OwnAgents(_) => Welcome::Tour,
			#[cfg(feature = "sample")]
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
	fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		match &self.page {
			Page::Intro(intro, _) => intro.update(cx, |intro, cx| intro.begin(cx)),
			Page::Writers if self.can_write(cx) => self.go_on(window, cx),
			Page::Writers => {}
			Page::OwnAgents(permission) if self.has_brought(permission, cx) => {
				self.go_on(window, cx);
			}
			Page::OwnAgents(_) => self.bring_agents(cx),
			#[cfg(feature = "sample")]
			Page::Devices(devices, _) if devices.read(cx).any() => self.go_on(window, cx),
			#[cfg(feature = "sample")]
			Page::Devices(..) => {}
			Page::Tour(tour, _) => tour.update(cx, |tour, cx| tour.next(cx)),
		}
	}

	fn place(&self, at: usize, cx: &App) -> Place {
		let own_agents = usize::from(!self.sources(cx).is_empty());
		// The drawings count the step of the devices, which the app does not have yet.
		let devices = usize::from(is_drawing(cx));
		Place {
			at,
			of: 1 + own_agents + devices,
		}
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
			#[cfg(feature = "sample")]
			Page::Devices(devices, _) => devices.clone().into_any_element(),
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
