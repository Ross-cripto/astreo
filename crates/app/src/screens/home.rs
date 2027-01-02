//! Where a task starts: what to do, in which project and with which agent.

pub mod empty_project;
mod first_words;
pub mod starter;

use std::sync::Arc;

use astreo_engine::Bot;
use astreo_ui::{IconName, TextExt, pane};
use gpui::{
	AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Role, Subscription, Window,
	div, prelude::*, px,
};

use self::{
	empty_project::{centered, column, heading},
	first_words::FirstWords,
	starter::{Starter, way_in, ways_in},
};
use crate::{
	AppState, Changed, Screen,
	chrome::{blank_screen, panes, top_bar},
	look,
	text::home as text,
};

/// How big the bot is on the first day.
const FACE: f32 = 112.;

pub struct HomeScreen {
	state: Entity<AppState>,
	starter: Entity<Starter>,
	/// Instead of it while there are no projects.
	first_words: Entity<FirstWords>,
	_subscription: Subscription,
}

impl Focusable for HomeScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		if self.state.read(cx).world.projects.is_empty() {
			self.first_words.focus_handle(cx)
		} else {
			self.starter.focus_handle(cx)
		}
	}
}

impl HomeScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| {
			// Who answers on the first day is known when the engine says what each bot is.
			if matches!(event, Changed::World | Changed::Bot(_)) {
				cx.notify();
			}
		});
		Self {
			starter: cx.new(|cx| Starter::new(None, state.clone(), window, cx)),
			first_words: cx.new(|cx| FirstWords::new(state.clone(), window, cx)),
			state,
			_subscription: subscription,
		}
	}

	/// There are no projects yet.
	fn first_day(&self, cx: &mut Context<Self>) -> AnyElement {
		let helper = helper(&self.state, cx);
		let bring = way_in(
			"bring-project",
			IconName::Branch,
			16.,
			text::bring_project(cx),
			cx,
		)
		.on_click(cx.listener(|this, _, _, cx| {
			this.state.update(cx, |state, cx| state.choose_project(cx));
		}));
		let mut ways = vec![bring];
		if helper.is_some() {
			let words = text::from_scratch(cx);
			let begin = way_in("from-scratch", IconName::Plus, 16., words, cx);
			let begin = begin.debug_selector(|| "from-scratch".into());
			ways.push(begin.on_click(cx.listener(|this, _, _, cx| {
				this.state.update(cx, |state, cx| state.begin_project(cx));
			})));
			let words = text::fix_others(cx);
			let fix = way_in("fix-others", IconName::PullRequest, 16., words, cx);
			ways.push(fix.on_click(cx.listener(|this, _, _, cx| {
				this.state.update(cx, |state, cx| state.add_project(cx));
			})));
		}
		let bar = top_bar(&self.state).when_some(helper.as_ref(), |bar, helper| {
			bar.child(look::bot(helper, 22., true))
				.child(div().weight(600.).child(helper.name.clone()))
		});
		let face = helper.as_ref().map(|helper| {
			let id = helper.id;
			div().flex().justify_center().mb(px(24.)).child(
				div()
					.id("helper")
					.role(Role::Button)
					.aria_label(helper.name.clone())
					.tab_index(0)
					.rounded_full()
					.relative()
					.size(px(FACE))
					// The face has a margin for what it does when it works.
					.child(div().absolute().inset(px(-FACE / 14.)).child(look::bot(
						helper,
						FACE * 8. / 7.,
						true,
					)))
					.on_click(cx.listener(move |this, _, _, cx| {
						this.state
							.update(cx, |state, cx| state.open(Screen::Bot(id), cx));
					})),
			)
		});
		let writer = helper
			.is_some()
			.then(|| div().mt(px(26.)).child(self.first_words.clone()));
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(bar)
			.child(
				panes().child(
					pane(true, cx).flex_1().child(
						centered("first-day").child(
							column()
								.children(face)
								.child(heading(text::first_question(cx)))
								.children(writer)
								.child(ways_in(ways, cx)),
						),
					),
				),
			)
			.into_any_element()
	}
}

/// The bot that adds projects by talking.
fn helper(state: &Entity<AppState>, cx: &App) -> Option<Arc<Bot>> {
	let state = state.read(cx);
	state.world.bot(state.helper()?).cloned()
}

impl Render for HomeScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		if !state.is_ready() {
			return blank_screen(&self.state, cx).into_any_element();
		}
		if state.world.projects.is_empty() {
			return self.first_day(cx);
		}
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(top_bar(&self.state))
			.child(
				panes().child(
					pane(true, cx).flex_1().child(
						div()
							.id("home")
							.flex_1()
							.min_h_0()
							.overflow_y_scroll()
							.flex()
							.flex_col()
							.items_center()
							.pt(px(108.))
							.px(px(32.))
							.child(
								column().child(heading(text::question(cx))).child(
									div().mt(px(26.)).pb(px(32.)).child(self.starter.clone()),
								),
							),
					),
				),
			)
			.into_any_element()
	}
}
