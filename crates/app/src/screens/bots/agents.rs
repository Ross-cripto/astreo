//! The agents that check the work of a task.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct AgentsScreen {
	state: Entity<AppState>,
}

impl AgentsScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for AgentsScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
