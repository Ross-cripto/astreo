//! The tasks of a project, the closed ones too.

use astreo_engine::ProjectId;
use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct ProjectTasksScreen {
	state: Entity<AppState>,
}

impl ProjectTasksScreen {
	pub fn new(
		_: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { state }
	}
}

impl Render for ProjectTasksScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		blank_screen(&self.state, cx)
	}
}
