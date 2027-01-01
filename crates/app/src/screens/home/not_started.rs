//! What the conversation of a task says when it could not start.

use astreo_engine::{Command, StartFailure, TaskId};
use astreo_ui::{ActiveTheme, IconName, TextExt, button, icon};
use gpui::{App, Entity, IntoElement, Role, div, prelude::*, px};

use super::starter::why;
use crate::{
	AppState,
	text::{failure::try_again, home as text},
};

pub fn not_started(
	task: TaskId,
	failure: &StartFailure,
	state: &Entity<AppState>,
	cx: &App,
) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let detail = match failure {
		StartFailure::NoFolder { path } => Some(path.display().to_string()),
		StartFailure::Other { detail } => Some(detail.trim().to_owned()),
		_ => None,
	};
	let project = state.read(cx).world.task(task).map(|task| task.project);
	let lost = matches!(failure, StartFailure::NoFolder { .. });
	let (find, again) = (state.clone(), state.clone());
	div()
		.id("not-started")
		.role(Role::Alert)
		.flex()
		.items_start()
		.gap(px(10.))
		.py(px(10.))
		.pl(px(13.))
		.pr(px(10.))
		.rounded(px(12.))
		.bg(theme.warn_soft)
		.child(
			div()
				.flex_none()
				.mt(px(3.))
				.child(icon(IconName::Warning).color(theme.warn_ink)),
		)
		.child(
			div()
				.flex_1()
				.min_w_0()
				.type_size(14., 20.)
				.child(text::not_started(cx))
				.child(
					div()
						.type_size(13., 18.)
						.text_color(theme.text_2)
						.child(why(failure, cx))
						.children(detail.filter(|detail| !detail.is_empty())),
				),
		)
		.when_some(project.filter(|_| lost), |notice, project| {
			notice.child(
				button("find-folder", text::find_folder(cx))
					.height(28.)
					.on_click(move |_, _, cx| {
						find.update(cx, |state, cx| state.find_project(project, cx));
					}),
			)
		})
		.child(
			button("start-again", try_again(cx))
				.height(28.)
				.on_click(move |_, _, cx| again.read(cx).send(Command::StartTask(task))),
		)
}
