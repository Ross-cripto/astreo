//! The rules of a project and the agents that check them.

use astreo_engine::ProjectId;
use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct HarnessScreen {
	state: Entity<AppState>,
}

impl HarnessScreen {
	pub fn new(
		_: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { state }
	}
}

impl Render for HarnessScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
