//! The bots and the agents, and the column that lists them.

use gpui::{App, BoxShadow, ElementId, Entity, FocusHandle, Hsla, Window, px};

use crate::{AppState, text::bots as text};

pub mod agents;
pub mod chat;
mod ideas;
pub mod market;
pub mod sidebar;
pub mod snag;
pub mod today;
pub mod writer;

/// A line inside the edge of a box.
fn inner_line(color: Hsla, width: f32) -> Vec<BoxShadow> {
	vec![
		BoxShadow::new(px(0.), px(0.), color)
			.spread_radius(px(width))
			.inset(),
	]
}

/// Follows what is inside a box with `id`, and says whether the keyboard is on it: what only shows
/// under the pointer has to show then too.
fn acts(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> (FocusHandle, bool) {
	let inside = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle());
	let inside = inside.read(cx).clone();
	let here = window.last_input_was_keyboard() && inside.contains_focused(window, cx);
	(inside, here)
}

/// A bot nobody has said anything about yet, which asks what it is for.
pub fn make_new_bot(state: &Entity<AppState>, cx: &mut App) {
	let (name, hello) = (text::new_bot(cx), text::new_bot_hello(cx));
	state.update(cx, |state, _| {
		state.make_bot(name.into(), hello.into(), None, None);
	});
}
