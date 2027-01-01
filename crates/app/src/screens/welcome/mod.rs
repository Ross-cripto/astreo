//! The first time: what Astreo is, the agents, the computers.

use gpui::{Context, Entity, FocusHandle, Render, Subscription, Window, div, prelude::*};

use crate::{
	AppState,
	actions::{Continue, WELCOME},
	chrome::{is_drawing, title_bar, window_buttons},
};
use intro::{Begin, Intro};

mod constellation;
mod intro;
mod motion;

pub struct WelcomeScreen {
	state: Entity<AppState>,
	page: Page,
	focus: FocusHandle,
}

/// What of it is in sight.
enum Page {
	Intro(Entity<Intro>, #[expect(dead_code)] Subscription),
}

impl WelcomeScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let intro = cx.new(|cx| Intro::new(window, cx));
		let begin = cx.subscribe_in(&intro, window, |_, _, _: &Begin, _, _| {});
		let focus = cx.focus_handle();
		focus.focus(window, cx);
		Self {
			state,
			page: Page::Intro(intro, begin),
			focus,
		}
	}
}

impl Render for WelcomeScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let bar = (!is_drawing(cx)).then(|| {
			title_bar("welcome-bar", window, cx)
				.absolute()
				.top_0()
				.left_0()
				.right_0()
				.pl(gpui::px(12.))
				.child(window_buttons(cx))
		});
		let page = match &self.page {
			Page::Intro(intro, _) => intro.clone(),
		};
		div()
			.key_context(WELCOME)
			.track_focus(&self.focus)
			.size_full()
			.relative()
			.on_action(cx.listener(|this, _: &Continue, window, cx| {
				if !this.focus.is_focused(window) {
					// What has the keyboard does its own.
					cx.propagate();
					return;
				}
				match &this.page {
					Page::Intro(intro, _) => intro.update(cx, |intro, cx| intro.begin(cx)),
				}
			}))
			.child(page)
			.children(bar)
	}
}
