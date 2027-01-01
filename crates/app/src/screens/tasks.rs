//! Several tasks side by side.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct TasksScreen {
	state: Entity<AppState>,
}

impl TasksScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for TasksScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
