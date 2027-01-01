//! The first time: what Astreo is, the agents, the computers.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct WelcomeScreen {
	state: Entity<AppState>,
}

impl WelcomeScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for WelcomeScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}

mod constellation;
