//! What there is to look at where nothing was said yet and nobody made a guardrail.

use astreo_engine::Command;
use astreo_ui::{ActiveTheme, TextExt};
use gpui::{App, Div, Role, Stateful, div, prelude::*, px};

use super::talk::{Talk, column};
use crate::{look, text::harness as text};

impl Talk {
	/// Takes the place of the conversation.
	pub(super) fn nothing_yet(&self, cx: &App) -> Div {
		let state = self.state.read(cx);
		let bot = state.helper().and_then(|bot| state.world.bot(bot));
		div()
			.flex_1()
			.min_h_0()
			.px(px(20.))
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.children(bot.map(|bot| div().mb(px(20.)).child(look::bot(bot, 92., true))))
			.child(
				div()
					.type_size(20., 28.)
					.weight(600.)
					.letter_spacing(-0.015)
					.text_center()
					.text_balance()
					.child(text::never(cx)),
			)
	}

	/// Some things that the person may not want either.
	pub(super) fn fears(&self, cx: &App) -> Div {
		let fears = [
			text::losing_data(cx),
			text::not_on_phones(cx),
			text::nobody_reads_it(cx),
		];
		let fears = fears.into_iter().enumerate();
		column(
			div()
				.flex()
				.flex_wrap()
				.justify_center()
				.gap(px(7.))
				.children(fears.map(|(index, fear)| self.fear(index, fear, cx))),
		)
	}

	fn fear(&self, index: usize, fear: &'static str, cx: &App) -> Stateful<Div> {
		let theme = cx.theme();
		let (state, project) = (self.state.clone(), self.project);
		let over = theme.fill_3;
		div()
			.id(("fear", index))
			.debug_selector(move || format!("fear-{index}"))
			.role(Role::Button)
			.aria_label(fear)
			.tab_index(0)
			.flex_none()
			.h(px(32.))
			.px(px(13.))
			.flex()
			.items_center()
			.rounded(px(16.))
			.bg(theme.fill_2)
			.type_size(13., 18.)
			.cursor_pointer()
			.hover(move |fear| fear.bg(over))
			.focus_visible(move |fear| fear.bg(over))
			.child(fear)
			.on_click(move |_, _, cx| {
				state.read(cx).send(Command::SayOfHarness {
					project,
					text: fear.into(),
				});
			})
	}
}

#[cfg(test)]
mod tests {
	use std::{
		sync::Arc,
		time::{Duration, Instant, SystemTime},
	};

	use astreo_engine::{Engine, Entry, Harnesses, ProjectId, Update, sample};
	use gpui::{Modifiers, TestAppContext};

	use super::*;

	#[gpui::test]
	fn what_a_person_may_fear_is_told_to_the_helper_by_pressing_it(cx: &mut TestAppContext) {
		// The engine answers from its own thread.
		cx.executor().allow_parking();
		let mut data = sample::data(SystemTime::now());
		let project = ProjectId(1);
		data.harness_talks.clear();
		let state = cx.update(|cx| {
			crate::prepare(cx);
			crate::start(Engine::start(data), cx)
		});
		let none = Harnesses::default();
		let of_window = state.clone();
		let (_, cx) = cx.add_window_view(|window, cx| Talk::new(project, of_window, window, cx));
		let start = Instant::now();
		let has_come = |state: &crate::AppState| {
			let harness = state.harnesses.of(project);
			harness.is_ok_and(|harness| harness.guardrails.len() > 3)
		};
		loop {
			cx.run_until_parked();
			if state.read_with(cx, |state, _| has_come(state)) {
				break;
			}
			assert!(start.elapsed() < Duration::from_secs(5), "no harness came");
			std::thread::sleep(Duration::from_millis(2));
		}
		assert!(cx.debug_bounds("fear-0").is_none(), "there are guardrails");
		state.update(cx, |state, cx| {
			state.apply(Update::Harnesses(Arc::new(none)), cx);
		});
		cx.run_until_parked();
		let fear = cx.debug_bounds("fear-1").expect("there are none now");
		cx.simulate_click(fear.center(), Modifiers::none());
		let start = Instant::now();
		loop {
			cx.run_until_parked();
			let talk = state.read_with(cx, |state, _| state.harness_talk(project));
			if let Some(entry) = talk.entries.first() {
				let Entry::Person { text } = &**entry else {
					panic!("{entry:?}");
				};
				let said = cx.update(|_, cx| text::not_on_phones(cx));
				assert_eq!(text.as_text(), Some(said));
				break;
			}
			assert!(start.elapsed() < Duration::from_secs(5), "it was not said");
			std::thread::sleep(Duration::from_millis(2));
		}
		assert!(cx.debug_bounds("fear-0").is_none(), "something was said");
	}
}
