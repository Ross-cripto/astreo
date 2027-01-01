//! The conversation with a bot and what it can do.

use astreo_engine::BotId;
use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct BotScreen {
	state: Entity<AppState>,
}

impl BotScreen {
	pub fn new(_: BotId, state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for BotScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
