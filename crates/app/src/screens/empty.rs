//! Nothing is open.

use astreo_ui::pane;
use gpui::{Context, Entity, Render, Window, div, prelude::*, px};

use crate::{AppState, chrome::top_bar};

pub struct EmptyScreen {
	state: Entity<AppState>,
}

impl EmptyScreen {
	pub fn new(state: Entity<AppState>) -> Self {
		Self { state }
	}
}

impl Render for EmptyScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(top_bar(&self.state))
			.child(
				div()
					.flex_1()
					.min_h_0()
					.flex()
					.pl(px(2.))
					.pr(px(6.))
					.pb(px(6.))
					.child(pane(false, cx).flex_1()),
			)
	}
}
