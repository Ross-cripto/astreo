//! Astreo's window: what the person sees and touches.
//!
//! The engine does the work and tells what there is; [`AppState`] keeps the last it told; each view
//! listens for its part and draws it. See `CLAUDE.md` for how to add a screen.

mod actions;
mod blocked;
#[cfg(feature = "sample")]
pub mod boards;
mod chrome;
mod known_code;
mod look;
mod marks;
mod screens;
mod sidebar;
mod state;
mod text;
mod workspace;

use astreo_engine::{Engine, StoreError, Update, Welcome};
use astreo_ui::Assets;
use async_channel::Receiver;
use gpui::{App, AppContext, Entity};

pub use state::{AppState, Changed, Layer, MarketPage, ProjectPage, Screen, SettingsPage, Side};
pub use workspace::Workspace;

/// The engine and what it tells.
pub type Started = (Engine, Receiver<Update>);

pub fn run() {
	gpui_platform::application()
		.with_assets(Assets)
		.run(|cx: &mut App| {
			prepare(cx);
			let options = workspace::window_options(cx);
			cx.spawn(async move |cx| {
				blocked::open_window(open_engine(), options, cx)
					.await
					.expect("the system can open a window");
				cx.update(|cx| cx.activate(true));
			})
			.detach();
		});
}

fn open_engine() -> Result<Started, StoreError> {
	#[cfg(feature = "sample")]
	if std::env::args().any(|argument| argument == "--sample") {
		let data = astreo_engine::sample::data(std::time::SystemTime::now());
		return Ok(Engine::start(data));
	}
	let path = astreo_engine::default_database().ok_or(StoreError::Other {
		detail: "HOME".into(),
	})?;
	Engine::open(&path)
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
