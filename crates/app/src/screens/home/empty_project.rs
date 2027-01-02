//! A project without tasks: what to do first in it.

use astreo_engine::ProjectId;
use astreo_ui::{IconName, TextExt, pane};
use gpui::{
	App, Context, Div, Entity, FocusHandle, Focusable, Render, SharedString, Window, div,
	prelude::*, px,
};

use super::starter::{Starter, way_in, ways_in};
use crate::{AppState, text::home as text};

pub struct EmptyProject {
	project: ProjectId,
	state: Entity<AppState>,
	starter: Entity<Starter>,
}

impl Focusable for EmptyProject {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.starter.focus_handle(cx)
	}
}

impl EmptyProject {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let starter = cx.new(|cx| Starter::new(Some(project), state.clone(), window, cx));
		Self {
			project,
			state,
			starter,
		}
	}
}

impl Render for EmptyProject {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let name = state
			.world
			.project(self.project)
			.map_or(String::new(), |project| project.name.clone());
		let page = state.tasks_page(self.project);
		let ideas = page.first_steps.iter().enumerate().map(|(ix, idea)| {
			let words = SharedString::from(idea);
			way_in(("idea", ix), IconName::Pencil, 15., words.clone(), cx).on_click(cx.listener(
				move |this, _, window, cx| {
					this.starter
						.update(cx, |starter, cx| starter.write(&words, window, cx));
				},
			))
		});
		let ideas: Vec<_> = ideas.collect();
		pane(true, cx).flex_1().child(
			centered("empty-project").child(
				column()
					.child(heading(text::first_in(&name, cx)))
					.child(div().mt(px(26.)).child(self.starter.clone()))
					.when(!ideas.is_empty(), |column| column.child(ways_in(ideas, cx))),
			),
		)
	}
}

/// What fills a pane with one thing in the middle, a bit over its centre.
pub fn centered(id: &'static str) -> gpui::Stateful<Div> {
	div()
		.id(id)
		.flex_1()
		.min_h_0()
		.overflow_y_scroll()
		.flex()
		.flex_col()
		.items_center()
		.justify_center()
		.px(px(32.))
		.pb(px(40.))
}

pub fn column() -> Div {
	div().flex_none().w_full().max_w(px(640.))
}

/// The question over the box to write.
pub fn heading(words: impl Into<SharedString>) -> Div {
	div()
		.text_center()
		.type_size(26., 34.)
		.weight(600.)
		.letter_spacing(-0.02)
		.text_balance()
		.child(words.into())
}
