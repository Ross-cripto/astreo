//! Astreo's window: what the person sees and touches.
//!
//! The engine does the work and tells what there is; [`AppState`] keeps the last it told; each view
//! listens for its part and draws it. See `CLAUDE.md` for how to add a screen.

mod actions;
mod alerts;
mod backgrounds;
mod blocked;
#[cfg(feature = "sample")]
pub mod boards;
mod bring;
pub mod browser;
mod chrome;
mod find;
mod keys;
mod known_code;
mod look;
mod marks;
mod menus;
mod motion;
mod place;
mod projects;
mod reach;
mod screens;
mod sidebar;
mod single;
mod state;
mod text;
mod updates;
mod window;
mod workspace;

use std::path::Path;

use astreo_engine::{Command, Engine, StoreError, Update, Welcome};
use astreo_ui::Assets;
use async_channel::Receiver;
use gpui::{App, AppContext, Entity};

pub use state::{AppState, Changed, Layer, MarketPage, ProjectPage, Screen, SettingsPage, Side};
pub use workspace::Workspace;

/// The engine and what it tells.
pub type Started = (Engine, Receiver<Update>);

pub fn run() {
	let database = if sampled() {
		None
	} else {
		astreo_engine::default_database()
	};
	// Before anything shows: a second start is only a way to get to the first.
	if database.as_deref().is_some_and(single::show_the_other) {
		return;
	}
	gpui_platform::application()
		.with_assets(Assets)
		.run(move |cx: &mut App| {
			prepare(cx);
			menus::init(cx);
			if let Some(database) = &database {
				place::init(database, cx);
			}
			let mut options = workspace::window_options(cx);
			place::restore(&mut options, cx);
			cx.spawn(async move |cx| {
				let engine = open_engine();
				// Another one may have started at the same moment.
				if matches!(engine, Err(StoreError::InUse))
					&& database.as_deref().is_some_and(single::show_the_other)
				{
					cx.update(|cx| cx.quit());
					return;
				}
				if let (Ok(_), Some(database)) = (&engine, &database) {
					cx.update(|cx| hear_later_starts(database, cx));
				}
				if let Ok((engine, _)) = &engine
					&& let Some(releases) = cx.update(updates::releases)
				{
					engine.send(Command::WatchReleases(releases));
				}
				blocked::open_window(engine, options, cx)
					.await
					.expect("the system can open a window");
				cx.update(|cx| cx.activate(true));
			})
			.detach();
		});
}

/// Shows the window when Astreo is started again.
fn hear_later_starts(database: &Path, cx: &mut App) {
	let asks = match single::listen(database) {
		Ok(asks) => asks,
		// The second one then says that Astreo is open, which is not wrong.
		Err(error) => return eprintln!("astreo: a second start will not be heard: {error}"),
	};
	cx.spawn(async move |cx| {
		while asks.recv().await.is_ok() {
			cx.update(window::bring_forward);
		}
	})
	.detach();
}

/// Whether the app shows the data of the drawings.
fn sampled() -> bool {
	cfg!(feature = "sample") && std::env::args().any(|argument| argument == "--sample")
}

fn open_engine() -> Result<Started, StoreError> {
	#[cfg(feature = "sample")]
	if sampled() {
		let data = astreo_engine::sample::data(std::time::SystemTime::now());
		let (engine, updates) = Engine::start(data);
		let pause = std::time::Duration::from_millis(700);
		let (mind, _) = astreo_engine::bots::Scripted::new(astreo_engine::sample::lines(), pause);
		engine.set_mind(std::sync::Arc::new(mind));
		return Ok((engine, updates));
	}
	let path = astreo_engine::default_database().ok_or(StoreError::Other {
		detail: "HOME".into(),
	})?;
	let started = Engine::open(&path)?;
	if let Some(data) = path.parent() {
		let minds = astreo_engine::Minds::new(data.to_owned());
		started.0.set_mind(std::sync::Arc::new(minds));
		// A bot thinks with the one that is signed in.
		started.0.send(astreo_engine::Command::FindWriters);
	}
	Ok(started)
}

/// The drawings are in Spanish, whatever the language of the computer.
#[cfg(feature = "sample")]
pub fn speak_spanish(cx: &mut App) {
	text::set_language(text::Language::Spanish, cx);
}

/// What has to be there before the first window.
pub fn prepare(cx: &mut App) {
	astreo_ui::init(cx);
	text::init(cx);
	actions::init(cx);
}

/// Keeps what the engine tells in the state every view reads.
pub fn start((engine, updates): Started, cx: &mut App) -> Entity<AppState> {
	let state = cx.new(|cx| AppState::new(engine, cx));
	// What is kept is told first, and says whether the person is still in the welcome. The window
	// opens there at once, without showing another screen before.
	let first = updates.recv_blocking().ok();
	if let Some(Update::Settings(settings)) = &first
		&& settings.welcome != Welcome::Done
	{
		state.update(cx, |state, _| {
			state.settings = settings.clone();
			state.screen = Screen::Welcome;
		});
	}
	let weak = state.downgrade();
	cx.spawn(async move |cx| {
		let mut first = first;
		while let Ok(update) = match first.take() {
			Some(update) => Ok(update),
			None => updates.recv().await,
		} {
			let more = std::iter::from_fn(|| updates.try_recv().ok());
			let batch: Vec<Update> = std::iter::once(update).chain(more).collect();
			let alive = weak.update(cx, |state, cx| {
				for update in batch {
					state.apply(update, cx);
				}
			});
			if alive.is_err() {
				return;
			}
		}
	})
	.detach();
	state
}
