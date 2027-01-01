//! The code of a project and its history.

use astreo_engine::ProjectId;
use astreo_ui::pane;
use gpui::{Context, Entity, Render, Window, div, prelude::*};

use super::project_bar;
use crate::{AppState, chrome::panes, state::ProjectPage};

pub struct CodeScreen {
	project: ProjectId,
	state: Entity<AppState>,
}

impl CodeScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Self {
		Self { project, state }
	}
}

impl Render for CodeScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Code,
				cx,
			))
			.child(panes().child(pane(false, cx).flex_1()))
	}
}
