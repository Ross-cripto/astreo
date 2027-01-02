//! How the app tells the person that something waits for them: the window of the notices, the
//! count on the icon, and the sound. The engine decides what interrupts; this shows it.

mod card;
#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(not(target_os = "macos"), path = "linux.rs")]
mod platform;
mod sound;
mod view;
mod words;

use std::{collections::HashMap, time::Duration};

use astreo_engine::{About, Agent, Alert, Command, Missed, NoticeCommand};
use gpui::{AnyWindowHandle, App, AppContext, Context, Entity, Global, Task, WindowHandle};

pub use view::Stack;

use crate::{
	Changed,
	state::{AppState, Layer, Screen, SettingsPage},
};

const TICK: Duration = Duration::from_secs(1);

pub struct Alerts {
	state: Entity<AppState>,
	main: AnyWindowHandle,
	window: Option<WindowHandle<Stack>>,
	opening: bool,
	/// How long each notice has been in sight without the pointer over them, by its serial.
	seen: HashMap<u64, Duration>,
	/// The pointer is over them.
	hovered: bool,
	/// The highest serial already said aloud.
	said: u64,
	/// The icon already jumped, and the person has not come since.
	bounced: bool,
	looking: Vec<About>,
	ages: Option<Task<()>>,
}

struct Watching(#[allow(dead_code, reason = "keeps it alive")] Entity<Alerts>);

impl Global for Watching {}

/// Tells the person of what waits, from now on. `main` is the window of the app.
pub fn watch(state: &Entity<AppState>, main: AnyWindowHandle, cx: &mut App) {
	// The notices of another engine lead nowhere in this one.
	if let Some(Watching(before)) = cx.try_global() {
		before.clone().update(cx, |it, cx| it.close(cx));
	}
	let alerts = cx.new(|cx| {
		cx.subscribe(state, |this: &mut Alerts, _, event, cx| match event {
			Changed::Inbox => this.hear(cx),
			Changed::Screen | Changed::Layer | Changed::World | Changed::Board => this.look(cx),
			Changed::Time => {
				this.state
					.read(cx)
					.send(Command::Notice(NoticeCommand::Tick));
			}
			_ => {}
		})
		.detach();
		Alerts {
			state: state.clone(),
			main,
			window: None,
			opening: false,
			seen: HashMap::new(),
			hovered: false,
			said: 0,
			bounced: false,
			looking: Vec::new(),
			ages: None,
		}
	});
	let watched = alerts.clone();
	main.update(cx, |_, window, cx| {
		watched.update(cx, |_, cx| {
			cx.observe_window_activation(window, |this, window, cx| {
				if window.is_window_active() {
					this.bounced = false;
				}
				let active = window.is_window_active();
				this.look_while(active, cx);
			})
			.detach();
		});
	})
	.ok();
	// On Linux the app ends with its last window, and a notice must not be what keeps it.
	let closing = alerts.downgrade();
	cx.on_window_closed(move |cx, closed| {
		if closed == main.window_id() {
			closing.update(cx, |this, cx| this.close(cx)).ok();
		}
	})
	.detach();
	platform::init(alerts.downgrade(), cx);
	alerts.update(cx, |this, cx| {
		this.look(cx);
		// What was told before anyone listened.
		this.hear(cx);
	});
	cx.set_global(Watching(alerts));
}

/// Where a notice leads.
#[derive(Clone, Copy)]
enum Place {
	Screen(Screen),
	Settings(SettingsPage),
}

impl From<About> for Place {
	fn from(about: About) -> Self {
		match about {
			About::Task(task) => Self::Screen(Screen::Task(task)),
			About::Bot(bot) => Self::Screen(Screen::Bot(bot)),
			About::Account(_) => Self::Settings(SettingsPage::Limits),
		}
	}
}

impl Alerts {
	fn look(&mut self, cx: &mut Context<Self>) {
		let main = self.main;
		// The window may be the one being updated right now.
		let alerts = cx.weak_entity();
		cx.defer(move |cx| {
			let active = main
				.update(cx, |_, window, _| window.is_window_active())
				.unwrap_or(false);
			alerts
				.update(cx, |this, cx| this.look_while(active, cx))
				.ok();
		});
	}

	/// Tells the engine what is in front of the person.
	fn look_while(&mut self, active: bool, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let looking = match state.screen {
			_ if !active => Vec::new(),
			_ if let Some(layer) = state.layer => match layer {
				Layer::Settings(SettingsPage::Usage | SettingsPage::Limits) => {
					Agent::ALL.map(About::Account).to_vec()
				}
				_ => Vec::new(),
			},
			Screen::Task(task) => vec![About::Task(task)],
			Screen::Tasks => {
				let side = &state.board.side;
				let shown = match side.one_at_a_time {
					true => side.in_focus().into_iter().collect(),
					false => side.tasks.clone(),
				};
				shown.into_iter().map(About::Task).collect()
			}
			Screen::Bot(bot) => vec![About::Bot(bot)],
			_ => Vec::new(),
		};
		if looking != self.looking {
			self.looking.clone_from(&looking);
			state.send(Command::Notice(NoticeCommand::Looking(looking)));
		}
	}

	/// What interrupts has changed.
	fn hear(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let inbox = state.inbox.clone();
		platform::badge(inbox.waiting);
		let mut news: Vec<String> = Vec::new();
		for alert in inbox.alerts.iter().filter(|alert| alert.serial > self.said) {
			news.push(card::card(alert, state, cx).spoken());
		}
		if let Some(missed) = inbox.missed.as_ref().filter(|it| it.serial > self.said) {
			news.push(crate::text::alerts::waiting(missed.about.len(), cx));
		}
		let newest = (inbox.alerts.iter().map(|alert| alert.serial))
			.chain(inbox.missed.as_ref().map(|it| it.serial))
			.max();
		self.said = self.said.max(newest.unwrap_or(0));
		self.seen.retain(|serial, _| {
			inbox.alerts.iter().any(|alert| alert.serial == *serial)
				|| inbox.missed.as_ref().is_some_and(|it| it.serial == *serial)
		});
		if !news.is_empty() {
			if state.settings.sound {
				platform::play(sound::wav(), cx);
			}
			let active = self
				.main
				.update(cx, |_, window, _| window.is_window_active())
				.unwrap_or(false);
			if !active && !self.bounced {
				self.bounced = true;
				platform::bounce();
			}
		}
		if inbox.alerts.is_empty() && inbox.missed.is_none() {
			self.close(cx);
		} else if self.window.is_none() && !self.opening {
			self.show(cx);
		}
		if !news.is_empty() {
			platform::announce(&news.join(". "));
		}
		platform::changed(&self.state, cx);
	}

	fn show(&mut self, cx: &mut Context<Self>) {
		let state = self.state.clone();
		let alerts = cx.weak_entity();
		// Its first size, until what is in it is measured.
		let options = platform::options(view::WIDTH, 200., cx);
		self.opening = true;
		let opened = cx.open_window(options, |window, cx| {
			astreo_ui::system_appearance_changed(window, cx);
			platform::prepare(window);
			cx.new(|cx| Stack::new(state, alerts, None, window, cx))
		});
		cx.spawn(async move |this, cx| {
			let opened = opened.await;
			this.update(cx, |this, cx| {
				this.opening = false;
				match opened {
					Ok(window) => {
						// It may not be wanted by the time it is there.
						let inbox = this.state.read(cx).inbox.clone();
						if inbox.alerts.is_empty() && inbox.missed.is_none() {
							window
								.update(cx, |_, window, _| window.remove_window())
								.ok();
							return;
						}
						this.window = Some(window);
						this.age(cx);
					}
					Err(error) => {
						// The notices of the desktop say it instead.
						eprintln!("astreo: no window for the notices: {error}");
						platform::without_window(&this.state, cx);
					}
				}
			})
			.ok();
		})
		.detach();
	}

	fn close(&mut self, cx: &mut Context<Self>) {
		self.ages = None;
		self.hovered = false;
		if let Some(window) = self.window.take() {
			cx.defer(move |cx| {
				window
					.update(cx, |_, window, _| window.remove_window())
					.ok();
			});
		}
	}

	/// Takes away each notice that has been in sight for as long as it lasts. Time the computer
	/// slept does not count, as nothing ticks then.
	fn age(&mut self, cx: &mut Context<Self>) {
		self.ages = Some(cx.spawn(async move |this, cx| {
			loop {
				cx.background_executor().timer(TICK).await;
				let alive = this.update(cx, |this, cx| {
					if this.hovered {
						return;
					}
					let state = this.state.read(cx);
					let (shown, _) = card::in_sight(&state.inbox);
					let lasting = shown
						.iter()
						.map(|alert| (alert.serial, Alert::lasts(alert.notice)))
						.chain(
							state
								.inbox
								.missed
								.iter()
								.map(|it| (it.serial, Missed::LASTS)),
						);
					for (serial, lasts) in lasting {
						let seen = this.seen.entry(serial).or_default();
						*seen += TICK;
						if *seen >= lasts {
							state.send(Command::Notice(NoticeCommand::Dismiss(serial)));
						}
					}
				});
				if alive.is_err() {
					return;
				}
			}
		}));
	}

	/// Opens the app on what a notice was about.
	fn open(&mut self, place: Place, cx: &mut Context<Self>) {
		let main = self.main;
		let state = self.state.clone();
		cx.defer(move |cx| {
			cx.activate(true);
			main.update(cx, |_, window, _| window.activate_window())
				.ok();
			state.update(cx, |state, cx| match place {
				Place::Screen(screen) => {
					state.show_layer(None, cx);
					state.open(screen, cx);
				}
				Place::Settings(page) => state.show_layer(Some(Layer::Settings(page)), cx),
			});
		});
	}
}
