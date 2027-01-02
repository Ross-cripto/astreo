//! The terminals of a project over the screen, for when no task is in sight.

use astreo_engine::{ProjectId, TaskId};
use astreo_ui::{HintAlign, HintSide, IconName, TextExt, float, icon_button};
use gpui::{
	App, Context, Entity, FocusHandle, Focusable, Render, Role, Subscription, Window, div,
	prelude::*, px,
};

use super::task::{TerminalsEvent, TerminalsView};
use crate::{AppState, text::search, text::terminal as text};

pub struct ProjectTerminal {
	project: ProjectId,
	state: Entity<AppState>,
	terminals: Entity<TerminalsView>,
	focus: FocusHandle,
	_subscription: Subscription,
}

impl ProjectTerminal {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let task = TaskId::terminals_of(project);
		let terminals = cx.new(|cx| TerminalsView::new(task, state.clone(), window, cx));
		let subscription = cx.subscribe(&terminals, |this, _, event, cx| match event {
			TerminalsEvent::Empty => {
				this.state
					.update(cx, |state, cx| state.show_layer(None, cx));
			}
		});
		// After the layer has taken the keyboard, so that it ends in the terminal.
		let entered = terminals.clone();
		window.defer(cx, move |window, cx| {
			entered.update(cx, |terminals, cx| terminals.enter(window, cx));
		});
		Self {
			project,
			state,
			terminals,
			focus: cx.focus_handle(),
			_subscription: subscription,
		}
	}
}

impl Focusable for ProjectTerminal {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for ProjectTerminal {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let world = &self.state.read(cx).world;
		let name = world.project(self.project).map(|it| it.name.clone());
		let title = search::terminal_in(name.as_deref().unwrap_or_default(), cx);
		let names = self
			.terminals
			.update(cx, |terminals, cx| terminals.names(4., cx));
		let size = window.viewport_size();
		float(cx)
			.id("project-terminal")
			.role(Role::Dialog)
			.aria_label(title.clone())
			.track_focus(&self.focus)
			.w((size.width - px(96.)).min(px(860.)))
			.h((size.height - px(96.)).min(px(560.)))
			.rounded(px(14.))
			.overflow_hidden()
			.flex()
			.flex_col()
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(12.))
					.h(px(40.))
					.pl(px(16.))
					.pr(px(8.))
					.child(div().flex_none().weight(500.).child(title))
					.child(div().flex_1().min_w_0().child(names))
					.child(
						icon_button("close-terminal", IconName::Close, text::close(cx))
							.size(26., 12.)
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(cx.listener(|this, _, _, cx| {
								this.state
									.update(cx, |state, cx| state.show_layer(None, cx));
							})),
					),
			)
			.child(div().flex_1().min_h_0().child(self.terminals.clone()))
	}
}
