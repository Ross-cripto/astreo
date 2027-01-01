//! Astreo's window: what the person sees and touches.
//!
//! The engine does the work and tells what there is; [`AppState`] keeps the last it told; each view
//! listens for its part and draws it. See `CLAUDE.md` for how to add a screen.

mod actions;
#[cfg(feature = "sample")]
pub mod boards;
mod chrome;
mod look;
mod screens;
mod sidebar;
mod state;
mod text;
mod workspace;

use astreo_engine::{Data, Engine, Update};
use astreo_ui::Assets;
use gpui::{App, AppContext, Entity, WindowHandle};

pub use state::{AppState, Changed, Screen};
pub use workspace::Workspace;

pub fn run() {
	gpui_platform::application()
		.with_assets(Assets)
		.run(|cx: &mut App| {
			prepare(cx);
			let state = start(data(), cx);
			cx.spawn(async move |cx| {
				open_window(state, cx)
					.await
					.expect("the system can open a window");
				cx.update(|cx| cx.activate(true));
			})
			.detach();
		});
}

fn data() -> Data {
	#[cfg(feature = "sample")]
	if std::env::args().any(|argument| argument == "--sample") {
		return astreo_engine::sample::data(std::time::SystemTime::now());
	}
	Data::default()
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

/// Starts the engine and keeps what it tells in the state every view reads.
pub fn start(data: Data, cx: &mut App) -> Entity<AppState> {
	let (engine, updates) = Engine::start(data);
	let state = cx.new(|cx| AppState::new(engine, cx));
	let weak = state.downgrade();
	cx.spawn(async move |cx| {
		while let Ok(update) = updates.recv().await {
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

async fn open_window(
	state: Entity<AppState>,
	cx: &mut gpui::AsyncApp,
) -> gpui::Result<WindowHandle<Workspace>> {
	let options = cx.update(|cx| workspace::window_options(cx));
	cx.open_window(options, |window, cx| {
		cx.new(|cx| Workspace::new(state, window, cx))
	})
	.await
}
