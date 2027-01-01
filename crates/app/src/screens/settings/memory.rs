//! What is remembered between tasks.

use gpui::{Context, Entity, Render, Window, prelude::*};

use super::page;
use crate::{AppState, text::settings as words};

/// The menu has the page once it is built.
pub(super) const BUILT: bool = false;

pub(super) struct MemoryPage {
	_state: Entity<AppState>,
}

impl MemoryPage {
	pub(super) fn new(state: Entity<AppState>, _: &mut Context<Self>) -> Self {
		Self { _state: state }
	}
}

impl Render for MemoryPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		page(words::memory(cx))
	}
}
