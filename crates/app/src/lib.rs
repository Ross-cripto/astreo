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
mod far;
mod find;
mod keys;
mod known_code;
mod look;
mod marks;
mod menus;
mod motion;
mod options;
mod paused;
mod place;
mod projects;
mod reach;
mod screens;
mod serve;
mod sidebar;
mod single;
mod state;
#[cfg(test)]
mod testing;
mod text;
mod updates;
mod window;
mod workspace;

use std::path::Path;

use astreo_engine::{
	Command, Engine, Failure, StoreError, Update, Welcome,
	link::{Home, Invitation},
};
use astreo_ui::Assets;
use async_channel::Receiver;
use gpui::{App, AppContext, Entity, Window};
use single::Asked;

pub use state::{AppState, Changed, Layer, MarketPage, ProjectPage, Screen, SettingsPage, Side};
pub use workspace::Workspace;

/// The engine and what it tells.
pub type Started = (Engine, Receiver<Update>);

pub fn run() {
	// Before anything else: the install script asks for the version where there may be no screen.
	if let Some(ended) = options::answer() {
		std::process::exit(ended);
	}
	if let Some(listen) = serve::asked() {
		std::process::exit(serve::serve(listen));
	}
	let database = if sampled() {
		None
	} else {
		astreo_engine::default_database()
	};
	// On Linux the system starts it again with the address that the person opened.
	let given = std::env::args().find(|given| given.parse::<Invitation>().is_ok());
	let asked = given.map_or(Asked::Show, Asked::Open);
	// Before anything shows: a second start is only a way to get to the first.
	let tell_the_other = {
		let asked = asked.clone();
		move |database: &Path| single::tell_the_other(database, &asked)
	};
	if database.as_deref().is_some_and(&tell_the_other) {
		return;
	}
	let app = gpui_platform::application().with_assets(Assets);
	// On macOS it says it to the one that is open.
	let (opened, opens) = async_channel::unbounded();
	app.on_open_urls(move |addresses| {
		for address in addresses {
			opened.try_send(Asked::Open(address)).ok();
		}
	});
	app.run(move |cx: &mut App| {
		prepare(cx);
		menus::init(cx);
		if let Some(database) = &database {
			place::init(database, cx);
			screens::task::left::init(database, cx);
		}
		let mut options = workspace::window_options(cx);
		place::restore(&mut options, cx);
		cx.spawn(async move |cx| {
			let engine = open_engine();
			// Another one may have started at the same moment.
			if matches!(engine, Err(StoreError::InUse))
				&& database.as_deref().is_some_and(&tell_the_other)
			{
				cx.update(|cx| cx.quit());
				return;
			}
			if let (Ok(_), Some(database)) = (&engine, &database) {
				cx.update(|cx| hear_later_starts(database, cx));
			}
			if let Ok((engine, _)) = &engine {
				cx.update(|cx| watch_releases(engine, cx));
			}
			blocked::open_window(engine, options, cx)
				.await
				.expect("the system can open a window");
			cx.update(|cx| {
				cx.activate(true);
				hear(asked, cx);
			});
			while let Ok(asked) = opens.recv().await {
				cx.update(|cx| hear(asked, cx));
			}
		})
		.detach();
	});
}

fn watch_releases(engine: &Engine, cx: &mut App) {
	if let Some(releases) = updates::releases(cx) {
		engine.send(Command::WatchReleases(releases));
	}
}

/// Does what Astreo was started or opened for. What to do with an address is for the person to say:
/// any page or program can open one.
fn hear(asked: Asked, cx: &mut App) {
	let Asked::Open(address) = asked else {
		return;
	};
	let Ok(invitation) = address.parse::<Invitation>() else {
		return;
	};
	let windows = cx.windows().into_iter();
	for window in windows.filter_map(|window| window.downcast::<Workspace>()) {
		window
			.update(cx, |workspace, _, cx| {
				let state = workspace.state().clone();
				state.update(cx, |state, cx| state.invite(invitation, cx));
			})
			.ok();
	}
}

/// Works with the engine there is to work with now: that of the computer that was just joined, or the
/// one of this computer when the other is left. `then` is what shows over it.
pub(crate) fn change_engine(
	state: &Entity<AppState>,
	then: Option<Layer>,
	window: &mut Window,
	cx: &mut App,
) {
	let closing = state.update(cx, |state, _| state.close());
	window
		.spawn(cx, async move |cx| {
			closing.await;
			cx.update(|window, cx| {
				if let Some(state) = blocked::show(open_engine(), window, cx) {
					state.update(cx, |state, cx| state.show_layer(then, cx));
				}
			})
			.ok();
		})
		.detach();
}

/// Shows the window when Astreo is started again.
fn hear_later_starts(database: &Path, cx: &mut App) {
	let asks = match single::listen(database) {
		Ok(asks) => asks,
		// The second one then says that Astreo is open, which is not wrong.
		Err(error) => return eprintln!("astreo: a second start will not be heard: {error}"),
	};
	cx.spawn(async move |cx| {
		while let Ok(asked) = asks.recv().await {
			cx.update(|cx| {
				window::bring_forward(cx);
				hear(asked, cx);
			});
		}
	})
	.detach();
}

/// Whether the app shows the data of the drawings.
fn sampled() -> bool {
	cfg!(feature = "sample") && std::env::args().any(|argument| argument == options::SAMPLE)
}

/// The engine of this computer, or that of the one it is a device of.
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
	let mut unreadable = None;
	if let Some(folder) = path.parent() {
		match Home::read(folder) {
			Ok(Some(home)) => return Ok(Engine::of(home, folder)?),
			Ok(None) => {}
			// Its own projects are there, and the other can be added again.
			Err(error) => unreadable = Some(error.to_string()),
		}
	}
	let opened = match Engine::open(&path) {
		// It may be one without a window, which lets them in.
		Err(StoreError::InUse) => {
			Engine::beside(&single::windows(&path)).map_err(|_| StoreError::InUse)
		}
		opened => {
			if let Ok((engine, _)) = &opened {
				think(engine, &path);
			}
			opened
		}
	};
	if let (Ok((engine, _)), Some(detail)) = (&opened, unreadable) {
		engine.tell_failure(Failure::HomeUnreadable { detail });
	}
	opened
}

/// Gives the bots of the engine that has the projects who thinks for them.
fn think(engine: &Engine, database: &Path) {
	if let Some(data) = database.parent() {
		engine.set_mind(std::sync::Arc::new(astreo_engine::Minds::new(data)));
		// A bot thinks with the one that is signed in.
		engine.send(astreo_engine::Command::FindWriters);
	}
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
		cx.update(|cx| {
			// Nobody closed it, so it failed.
			if let Some(state) = weak.upgrade().filter(|state| !state.read(cx).is_closing()) {
				blocked::stop(&state, cx);
			}
		});
	})
	.detach();
	state
}
