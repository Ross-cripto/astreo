//! The column of the bots, in place of the one of the projects.

use astreo_ui::{HintAlign, HintSide, IconName, icon_button};
use gpui::{Context, Entity, Render, Window, div, prelude::*, px};

use crate::{AppState, chrome::title_bar, state::Side, text::sidebar as text};

pub struct BotsSidebar {
	state: Entity<AppState>,
}

impl BotsSidebar {
	pub fn new(state: Entity<AppState>, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for BotsSidebar {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div().size_full().child(
			title_bar("bots-bar", window, cx).px(px(6.)).child(
				div().ml_auto().child(
					icon_button("to-projects", IconName::ChevronLeft, text::projects(cx))
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state
								.update(cx, |state, cx| state.show_side(Side::Projects, cx));
						})),
				),
			),
		)
	}
}
