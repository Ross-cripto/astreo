//! A project: what it has used, its tasks, its code and its rules, each in its page.

pub mod code;
pub mod harness;
pub mod settings;
pub mod summary;
pub mod tasks;

use astreo_engine::{ProjectId, TaskState};
use astreo_ui::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, dot, icon, icon_button};
use gpui::{App, Entity, IntoElement, Role, div, prelude::*, px};

use crate::{
	AppState, Screen,
	chrome::{TopBar, top_bar},
	state::ProjectPage,
	text::project as text,
};

const PAGES: [(ProjectPage, IconName); 4] = [
	(ProjectPage::Summary, IconName::Overview),
	(ProjectPage::Tasks, IconName::Tasks),
	(ProjectPage::Code, IconName::Code),
	(ProjectPage::Harness, IconName::Shield),
];

fn name(page: ProjectPage, cx: &App) -> &'static str {
	match page {
		ProjectPage::Summary => text::summary(cx),
		ProjectPage::Tasks => text::tasks(cx),
		ProjectPage::Code => text::code(cx),
		ProjectPage::Harness => text::harness(cx),
	}
}

/// The bar of every page of a project: the one in sight has its name, the others only their icon.
pub fn project_bar(
	state: &Entity<AppState>,
	project: ProjectId,
	page: ProjectPage,
	cx: &App,
) -> TopBar {
	let world = state.read(cx).world.clone();
	let known = world.project(project);
	let waiting = known.map_or(0, |project| {
		project
			.tasks
			.iter()
			.filter(|task| matches!(task.state, TaskState::Waiting(_)))
			.count()
	});
	let waiting = waiting + state.read(cx).tasks_page(project).missing_keys.len();
	let pages = PAGES.map(|(to, glyph)| {
		let (state, name) = (state.clone(), name(to, cx));
		if to == page {
			return current(glyph, name, cx).into_any_element();
		}
		let waits = to == ProjectPage::Tasks && waiting > 0;
		let button = icon_button(("project-page", to as usize), glyph, name)
			.size(28., 16.)
			.width(34.)
			.hint(
				HintSide::Below,
				// Centred, the first one would leave the pane.
				if to == ProjectPage::Summary {
					HintAlign::Left
				} else {
					HintAlign::Center
				},
			)
			.on_click(move |_, _, cx| {
				state.update(cx, |state, cx| state.open(Screen::Project(project, to), cx));
			});
		let button = if waits {
			let said = text::tasks_waiting(waiting, cx);
			button.count(waiting.to_string(), cx.theme().warn, said)
		} else {
			button
		};
		div()
			.relative()
			.flex_none()
			.child(button)
			.when(waits, |tab| {
				tab.child(
					dot(cx.theme().warn, 6.)
						.absolute()
						.top(px(4.))
						.right(px(6.)),
				)
			})
			.into_any_element()
	});
	top_bar(state)
		.child(
			div()
				.flex()
				.items_center()
				.gap(px(2.))
				.ml(px(-10.))
				.children(pages),
		)
		.action(settings::project_settings(state, project))
}

fn current(glyph: IconName, name: &'static str, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	div()
		.id("current-page")
		.role(Role::Heading)
		.aria_label(name)
		.flex_none()
		.flex()
		.items_center()
		.gap(px(7.))
		.h(px(28.))
		.pl(px(9.))
		.pr(px(11.))
		.rounded(px(7.))
		.bg(theme.fill_3)
		.text_color(theme.text_1)
		.weight(500.)
		.child(icon(glyph).size(16.))
		.child(name)
}
