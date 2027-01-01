//! The tasks of a project, the closed ones too.

use astreo_engine::ProjectId;
use astreo_ui::pane;
use gpui::{
	App, Context, Entity, FocusHandle, Focusable, Render, Subscription, Window, div, prelude::*,
};

use super::project_bar;
use crate::{
	AppState, Changed, chrome::panes, screens::home::empty_project::EmptyProject,
	state::ProjectPage,
};

pub struct ProjectTasksScreen {
	project: ProjectId,
	state: Entity<AppState>,
	/// What there is while it has no tasks.
	empty: Entity<EmptyProject>,
	_subscription: Subscription,
}

impl Focusable for ProjectTasksScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.empty.focus_handle(cx)
	}
}

impl ProjectTasksScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| {
			if *event == Changed::World {
				cx.notify();
			}
		});
		Self {
			project,
			empty: cx.new(|cx| EmptyProject::new(project, state.clone(), window, cx)),
			state,
			_subscription: subscription,
		}
	}

	#[cfg(feature = "sample")]
	pub fn empty(&self) -> &Entity<EmptyProject> {
		&self.empty
	}
}

impl Render for ProjectTasksScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let known = self.state.read(cx).world.project(self.project);
		let empty = known.is_some_and(|project| project.tasks.is_empty());
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Tasks,
				cx,
			))
			.child(panes().map(|panes| {
				if empty {
					panes.child(self.empty.clone())
				} else {
					panes.child(pane(false, cx).flex_1())
				}
			}))
	}
}
