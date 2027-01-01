//! What an agent may do without asking.

use gpui::{Context, Entity, Render, Window, prelude::*};

use super::page;
use crate::{AppState, text::settings as words};

/// The menu has the page once it is built.
pub(super) const BUILT: bool = false;

pub(super) struct PermissionsPage {
	_state: Entity<AppState>,
}

impl PermissionsPage {
	pub(super) fn new(state: Entity<AppState>, _: &mut Context<Self>) -> Self {
		Self { _state: state }
	}
}

impl Render for PermissionsPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		page(words::permissions(cx))
	}
}
