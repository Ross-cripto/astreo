//! The bots and the agents, and the column that lists them.

use gpui::{App, Entity};

use crate::{AppState, text::bots as text};

pub mod agents;
pub mod chat;
mod ideas;
pub mod market;
pub mod sidebar;
pub mod today;

/// A bot nobody has said anything about yet, which asks what it is for.
pub fn make_new_bot(state: &Entity<AppState>, cx: &mut App) {
	let (name, hello) = (text::new_bot(cx), text::new_bot_hello(cx));
	state.update(cx, |state, _| {
		state.make_bot(name.into(), hello.into(), None, None);
	});
}
