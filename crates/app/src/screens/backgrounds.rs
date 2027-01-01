//! Every picture that can go behind the window.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct BackgroundsScreen {
	state: Entity<AppState>,
}

impl BackgroundsScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for BackgroundsScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
