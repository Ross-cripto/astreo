//! Astreo keeping itself up to date: the engine does it, and this says from where and restarts.

use std::path::{Path, PathBuf};

use astreo_engine::{
	Command,
	release::{Fetch, Releases, installed_at},
};
use gpui::{App, Entity, Global, SharedString, Window};

use crate::{AppState, text::app as text};

/// The public half of the key that signs releases, and the comments around it.
const KEY: &str = include_str!("../../../packaging/update.pub");

/// The program that runs, as it was found before anything took its place.
struct Program(PathBuf);

impl Global for Program {}

fn key(file: &str) -> Option<&str> {
	file.lines()
		.map(str::trim)
		.find(|line| !line.is_empty() && !line.starts_with("untrusted comment"))
}

/// Where to look for newer versions, if this copy is one that updates itself: it was built with a
/// key and the person installed it.
pub fn releases(cx: &mut App) -> Option<Releases> {
	let program = std::env::current_exe().ok()?;
	cx.set_global(Program(program.clone()));
	releases_of(&program)
}

/// The same, for the one that runs without a window.
pub fn releases_of(program: &Path) -> Option<Releases> {
	Some(Releases {
		from: concat!(env!("CARGO_PKG_REPOSITORY"), "/releases").into(),
		key: key(KEY)?.into(),
		current: env!("CARGO_PKG_VERSION").into(),
		installed: installed_at(program)?,
	})
}

/// Quits, which waits for what runs in the tasks, and opens the new one.
pub fn restart(cx: &mut App) {
	// macOS opens the bundle again by itself, and that is already the new one.
	if cfg!(not(target_os = "macos"))
		&& let Some(Program(program)) = cx.try_global::<Program>()
	{
		cx.set_restart_path(program.clone());
	}
	cx.restart();
}

/// What there is to say of a newer version, and what its button does.
pub struct Said {
	pub name: String,
	pub how: SharedString,
	pub press: Option<(SharedString, Press)>,
}

#[derive(Clone, Copy)]
pub enum Press {
	Restart,
	Update,
}

pub fn said(state: &AppState, cx: &App) -> Option<Said> {
	let (version, how, press) = match (&state.release, &state.newer) {
		(Some(version), _) => (
			version,
			text::ready_when(cx),
			Some((text::restart(cx), Press::Restart)),
		),
		(None, Some(newer)) => {
			let (how, press) = match newer.fetch {
				Fetch::Waits => (text::newer(cx), Some(text::update(cx))),
				Fetch::Comes => (text::coming(cx), None),
				Fetch::Failed => (text::not_brought(cx), Some(text::update(cx))),
			};
			(
				&newer.version,
				how,
				press.map(|label| (label, Press::Update)),
			)
		}
		(None, None) => return None,
	};
	Some(Said {
		name: text::ready(version, cx),
		how: how.into(),
		press: press.map(|(label, press)| (label.into(), press)),
	})
}

impl Press {
	pub fn act(self, state: &Entity<AppState>, _: &mut Window, cx: &mut App) {
		match self {
			Self::Restart => restart(cx),
			Self::Update => state.read(cx).send(Command::UpdateNow),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_key_is_the_line_that_is_not_a_comment() {
		assert_eq!(key("untrusted comment: a\n\n"), None);
		assert_eq!(key("untrusted comment: a\nRWQabc\n"), Some("RWQabc"));
	}
}
