//! Where a task starts: what to do, in which project and with which agent.

use gpui::{Context, Entity, Render, Window, prelude::*};

use crate::{AppState, chrome::blank_screen};

pub struct HomeScreen {
	state: Entity<AppState>,
}

impl HomeScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, _: &mut Context<Self>) -> Self {
		Self { state }
	}
}

impl Render for HomeScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		#[cfg(feature = "sample")]
		if cx.has_global::<crate::boards::Drawing>() {
			return still(&self.state, cx);
		}
		blank_screen(&self.state, cx)
	}
}

/// What the drawings of the backgrounds have over them, until the real one is here.
#[cfg(feature = "sample")]
fn still(state: &Entity<AppState>, cx: &gpui::App) -> gpui::Div {
	use astreo_ui::{
		ActiveTheme, AgentMark, IconName, TextExt, TileLook, agent_mark, composer, icon,
		icon_button, pane, pill, tile,
	};
	use gpui::{div, px};

	use crate::chrome::{panes, top_bar};

	let theme = cx.theme();
	let project = div()
		.flex()
		.items_center()
		.gap(px(7.))
		.h(px(28.))
		.px(px(9.))
		.weight(500.)
		.text_color(theme.text_1)
		.child(tile(TileLook::ALL[0], 16.))
		.child("recetario")
		.child(icon(IconName::ChevronDown).size(11.).color(theme.text_3));
	let action = |id, icon| icon_button(id, icon, "").size(30., 14.);
	let mark = agent_mark(AgentMark::Claude, 13., false, cx).into_any_element();
	let writer = composer("Cuéntamelo con tus palabras")
		.child(pill("model", "Opus 5.6", Some(mark), cx).ml(px(-4.)))
		.child(project)
		.action(action("bring", IconName::Mention))
		.action(action("dictate", IconName::Microphone))
		.action(
			action("send", IconName::Enter)
				.radius(15.)
				.background(theme.fill_3)
				.color(theme.text_1),
		);
	let title = div()
		.type_size(26., 34.)
		.weight(600.)
		.letter_spacing(-0.02)
		.text_center()
		.child("¿Qué hacemos hoy?");
	let column = div().w_full().max_w(px(640.)).mx_auto().child(title);
	div()
		.size_full()
		.flex()
		.flex_col()
		.child(top_bar(state))
		.child(
			panes().child(
				pane(true, cx)
					.flex_1()
					.pt(px(108.))
					.px(px(32.))
					.child(column.child(div().mt(px(26.)).child(writer))),
			),
		)
}
