//! What a project has used and what came of it.

use astreo_engine::ProjectId;
use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct SummaryScreen {
	state: Entity<AppState>,
}

impl SummaryScreen {
	pub fn new(
		_: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { state }
	}
}

impl Render for SummaryScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
