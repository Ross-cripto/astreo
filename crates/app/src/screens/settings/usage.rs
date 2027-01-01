//! How much of each plan is left.

use gpui::{Context, Entity, Render, Window, prelude::*};

use super::page;
use crate::{AppState, text::settings as words};

/// The menu has the page once it is built.
pub(super) const BUILT: bool = false;

pub(super) struct UsagePage {
	_state: Entity<AppState>,
}

impl UsagePage {
	pub(super) fn new(state: Entity<AppState>, _: &mut Context<Self>) -> Self {
		Self { _state: state }
	}
}

impl Render for UsagePage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		page(words::usage(cx))
	}
}
