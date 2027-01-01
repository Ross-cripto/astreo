//! The code of a project and its history.

use astreo_engine::ProjectId;
use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct CodeScreen {
	state: Entity<AppState>,
}

impl CodeScreen {
	pub fn new(
		_: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { state }
	}
}

impl Render for CodeScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
