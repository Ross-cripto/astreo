//! Agents to add: made for Astreo, or already in the person's computers.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen, state::MarketPage};

pub struct MarketScreen {
	state: Entity<AppState>,
}

impl MarketScreen {
	pub fn new(
		_: MarketPage,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { state }
	}
}

impl Render for MarketScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
