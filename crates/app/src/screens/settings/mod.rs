//! What the person chooses for the whole app, a page for each thing.

use gpui::{App, Context, Entity, FocusHandle, Focusable, Render, Window, div, prelude::*};

use crate::{AppState, state::SettingsPage};

pub struct SettingsView {
	focus: FocusHandle,
}

impl SettingsView {
	pub fn new(
		_: SettingsPage,
		_: Entity<AppState>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		Self {
			focus: cx.focus_handle(),
		}
	}
}

impl Focusable for SettingsView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for SettingsView {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div().track_focus(&self.focus)
	}
}
