//! The picture behind the window: whole where a task starts, and a faint drawing at the foot of the
//! panes while the person works.

mod behind;
mod catalog;
#[cfg(test)]
mod contrast;
mod develop;
mod menu;
mod tile;

use std::{sync::Arc, time::Duration};

use astreo_engine::{Background, Command, Failure, PhotoFailure, Settings, reach::Dropped};
use astreo_ui::{Backdrop, set_backdrop, set_over_picture};
use gpui::{
	App, AppContext, AsyncApp, Context, Entity, FocusHandle, FutureExt, KeyDownEvent,
	PathPromptOptions, Task, TaskExt, Window, WindowAppearance,
};

pub use behind::{GALLERY, behind, sheet};
pub use catalog::GROUPS;
pub use menu::{BackgroundMenu, choices};
pub use tile::{Choice, Thumbs, add_tile, reveal};

use crate::{AppState, Changed, Screen, far::Kept};
use develop::{Developed, Source};

/// What is behind the window, and what is on its way.
#[derive(Default)]
pub struct Behind {
	shown: Option<Arc<Developed>>,
	/// What was last asked for, in a dark window or in a light one.
	wanted: Option<(Source, bool)>,
	developing: Option<Task<()>>,
	/// The small gallery is open.
	choosing: bool,
	/// A photo is being copied.
	taking_photo: bool,
	/// The last one chosen out of the few the small gallery always has.
	other: Option<Choice>,
	/// Where the person was when the full gallery opened.
	pub(crate) came_from: Screen,
}

impl Behind {
	/// What shows now: the last one, until the one chosen after it is ready.
	pub fn shown(&self) -> Option<&Arc<Developed>> {
		self.shown.as_ref()
	}

	pub fn is_choosing(&self) -> bool {
		self.choosing
	}

	pub fn is_taking_photo(&self) -> bool {
		self.taking_photo
	}

	pub fn other(&self) -> Option<Choice> {
		self.other.clone()
	}

	/// The engine told something that may be the end of copying a photo.
	pub(crate) fn hear_settings(&mut self, before: &Settings, now: &Settings) {
		if before.photo != now.photo {
			self.taking_photo = false;
		}
	}

	pub(crate) fn hear_failure(&mut self) {
		self.taking_photo = false;
	}

	/// The photo may be in another computer that was not there. It is read again the next time that
	/// the settings are told.
	pub(crate) fn hear_back(&mut self) {
		if self.shown.is_none() {
			self.wanted = None;
		}
	}
}

fn source(settings: &Settings, cx: &App) -> Option<Source> {
	match &settings.background {
		Background::None => None,
		// A newer Astreo may have had one that this one does not.
		Background::Picture(id) => catalog::find(id).map(Source::Picture),
		Background::Photo => {
			(settings.photo.clone()).map(|path| Source::Photo(Kept::new(path, cx)))
		}
	}
}

impl AppState {
	/// The picture shows whole here; on any other screen it is a faint drawing.
	pub(crate) fn shows_whole(&self) -> bool {
		matches!(self.screen, Screen::Home | Screen::Backgrounds)
	}

	/// Starts to develop the picture of the settings, unless it is the one there is.
	pub(crate) fn develop_background(&mut self, dark: bool, cx: &mut Context<Self>) {
		let wanted = source(&self.settings, cx).map(|source| (source, dark));
		if wanted == self.behind.wanted {
			return;
		}
		self.behind.wanted.clone_from(&wanted);
		let Some((source, dark)) = wanted else {
			self.behind.developing = None;
			self.behind.shown = None;
			cx.emit(Changed::Background);
			return;
		};
		let svg = cx.svg_renderer();
		let developed = cx.background_spawn(async move {
			let developed = develop::develop(&source, dark, &svg);
			(source, developed)
		});
		self.behind.developing = Some(cx.spawn(async move |state, cx| {
			let (source, developed) = developed.await;
			state
				.update(cx, |state, cx| {
					state.behind.shown = developed.ok().map(Arc::new);
					let (is_there, photo) = (state.is_there(), source);
					if let (None, Source::Photo(Kept { path, .. }), true) =
						(&state.behind.shown, photo, is_there)
					{
						state.failure = Some(Failure::Photo(PhotoFailure::NotFound { path }));
						cx.emit(Changed::Failure);
					}
					cx.emit(Changed::Background);
				})
				.ok();
		}));
	}

	/// What the person chose.
	pub fn background(&self) -> Choice {
		match &self.settings.background {
			Background::None => Choice::None,
			Background::Picture(id) => catalog::find(id).map_or(Choice::None, Choice::Picture),
			Background::Photo if self.settings.photo.is_some() => Choice::Photo,
			Background::Photo => Choice::None,
		}
	}

	/// Closes the full gallery.
	pub fn leave_backgrounds(&mut self, cx: &mut Context<Self>) {
		let before = self.behind.came_from;
		self.open(
			if self.exists(before) {
				before
			} else {
				Screen::Home
			},
			cx,
		);
	}

	pub fn choose_background(&mut self, choice: Choice, cx: &mut Context<Self>) {
		let background = match &choice {
			Choice::None => Background::None,
			Choice::Picture(picture) => Background::Picture(picture.id.into()),
			Choice::Photo => Background::Photo,
		};
		if !menu::is_fixed(&choice) {
			self.behind.other = Some(choice);
		}
		self.change_settings(|settings| settings.background = background);
		cx.emit(Changed::Background);
	}

	/// Lets the person choose a photo of their computer.
	pub fn choose_photo(&mut self, cx: &mut Context<Self>) {
		let chosen = cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: false,
			prompt: None,
		});
		cx.spawn(async move |state, cx| {
			let Ok(Ok(Some(paths))) = chosen.await else {
				return Ok(());
			};
			state.update(cx, |state, cx| {
				if let Some(path) = paths.into_iter().next() {
					state.behind.taking_photo = true;
					state.send(Command::TakePhoto(Dropped::File(path)));
					cx.emit(Changed::Background);
				}
			})
		})
		.detach_and_log_err(cx);
	}

	/// Opens or closes the small gallery, which goes over the screen where a task starts.
	pub fn show_background_menu(&mut self, choosing: bool, cx: &mut Context<Self>) {
		if self.behind.choosing != choosing {
			self.behind.choosing = choosing;
			cx.emit(Changed::Background);
		}
	}
}

/// Moves the keyboard among what an open gallery has, and never out of it.
pub fn walk(gallery: &FocusHandle, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
	let back = match event.keystroke.key.as_str() {
		"tab" => event.keystroke.modifiers.shift,
		"left" | "up" => true,
		"right" | "down" => false,
		_ => return,
	};
	cx.stop_propagation();
	// It goes round the whole window, so it always comes back to a tile, if there is any.
	let mut first = None;
	loop {
		if back {
			window.focus_prev(cx);
		} else {
			window.focus_next(cx);
		}
		if gallery.contains_focused(window, cx) {
			return;
		}
		let now = window.focused(cx);
		if now.is_none() || now == first {
			return gallery.focus(window, cx);
		}
		first = first.or(now);
	}
}

/// Gives every pane and every colour what they need to go over what is behind them.
pub fn dress(state: &Entity<AppState>, cx: &mut App) {
	let now = state.read(cx);
	let shown = now.behind.shown();
	let backdrop = match shown {
		None => Backdrop::Plain,
		Some(_) if now.shows_whole() => Backdrop::Clear,
		Some(picture) => Backdrop::Faint(picture.drawing(behind::around(now))),
	};
	let over_picture = shown.is_some();
	set_over_picture(over_picture, cx);
	set_backdrop(backdrop, cx);
}

/// How long the window can wait for its picture before it opens without it.
const LONGEST_WAIT: Duration = Duration::from_millis(400);

/// Waits for what the window needs to open as it will stay: the settings and the picture.
pub async fn ready(state: &Entity<AppState>, cx: &mut AsyncApp) {
	let (tell, told) = async_channel::unbounded();
	let _listening = cx.update(|cx| {
		cx.subscribe(state, move |_, event, _| {
			tell.try_send(*event).ok();
		})
	});
	let wait = async {
		// The engine tells of the settings before the world.
		while told.recv().await.is_ok_and(|event| event != Changed::World) {}
		let developing = cx.update(|cx| {
			let dark = match state.read(cx).settings.appearance {
				astreo_engine::Appearance::System => matches!(
					cx.window_appearance(),
					WindowAppearance::Dark | WindowAppearance::VibrantDark
				),
				astreo_engine::Appearance::Dark => true,
				astreo_engine::Appearance::Light => false,
			};
			state.update(cx, |state, cx| {
				state.develop_background(dark, cx);
				state.behind.developing.is_some()
			})
		});
		while developing
			&& told
				.recv()
				.await
				.is_ok_and(|event| event != Changed::Background)
		{}
	};
	let executor = cx.background_executor().clone();
	// Later is better than never: the picture arrives when it is ready.
	wait.with_timeout(LONGEST_WAIT, &executor).await.ok();
}
