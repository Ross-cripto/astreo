//! Finds a project, a task, a file or something to do, from anywhere.

use gpui::{App, Context, Entity, FocusHandle, Focusable, Render, Window, div, prelude::*};

use crate::AppState;

pub struct Search {
	focus: FocusHandle,
}

impl Search {
	pub fn new(_: Entity<AppState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
		Self {
			focus: cx.focus_handle(),
		}
	}
}

impl Focusable for Search {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for Search {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div().track_focus(&self.focus)
	}
}
