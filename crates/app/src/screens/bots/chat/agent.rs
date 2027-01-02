//! An agent for one job that a bot makes for the person: all that a yes would make of it.

use astreo_engine::{NewAgent, SpecialistId, bots::Choices, others::is_yes};
use astreo_ui::{ActiveTheme, IconName, TextExt, card};
use gpui::{App, Div, div, prelude::*, px};

use super::{pieces::row, talk::TalkView};
use crate::{look, text::agents as words};

/// Whether it is there because of this yes, and then it can still be read where it was given.
pub(super) fn is_made(question: &Choices) -> bool {
	let answer = question.answer.as_deref();
	question.agent.is_some() && answer.and_then(is_yes) == Some(true)
}

impl TalkView {
	/// How one that the person has is called.
	pub(super) fn agent_name(&self, id: SpecialistId, cx: &App) -> Option<String> {
		let agents = &self.state.read(cx).agents;
		let agent = agents.mine.iter().find(|agent| agent.id == id)?;
		Some(words::name_of(agent, cx))
	}

	pub(super) fn new_agent(&self, agent: &NewAgent, waits: bool, cx: &App) -> Div {
		let theme = cx.theme();
		// Once it is made, the one it changes is this one.
		let changes = agent.changes.filter(|_| waits);
		let changes = changes.and_then(|id| self.agent_name(id, cx));
		let changes = changes.map(|name| row(IconName::Swap, words::instead(&name, cx), cx));
		let may = match agent.writes {
			true => row(IconName::Pencil, words::changes_files(cx).into(), cx),
			false => row(IconName::Eye, words::changes_nothing(cx).into(), cx),
		};
		let when = row(
			IconName::Clock,
			words::comes_when(agent.when, cx).into(),
			cx,
		);
		// As it was written: drawn as a document, something of it could not be seen.
		let told = div()
			.debug_selector(|| "told".into())
			.px(px(14.))
			.pt(px(11.))
			.pb(px(13.))
			.border_t_1()
			.border_color(theme.line_1)
			.child(
				div()
					.mb(px(4.))
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(words::is_told(cx)),
			)
			.child(
				div()
					.type_size(13., 19.)
					.text_color(theme.text_2)
					.child(agent.instructions.clone()),
			);
		card(cx)
			.rounded(px(10.))
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(12.))
					.px(px(14.))
					.py(px(11.))
					.child(look::face("new-agent", agent.face, 36.))
					.child(
						div()
							.min_w_0()
							.child(
								div()
									.type_size(14., 20.)
									.weight(600.)
									.child(agent.name.clone()),
							)
							.child(
								div()
									.type_size(13., 18.)
									.text_color(theme.text_2)
									.child(agent.line.clone()),
							),
					),
			)
			.children(changes)
			.child(may)
			.child(when)
			.child(told)
	}
}

#[cfg(test)]
mod tests {
	use std::{sync::Arc, time::SystemTime};

	use astreo_engine::{
		Source,
		bots::{Piece, What},
		sample::{self, AYUDANTE},
	};
	use gpui::{Modifiers, TestAppContext, point, px};

	use super::*;
	use crate::{AppState, Screen, screens::bots::chat::project::tests::open};

	/// Whether a bot said something like it in the talk.
	fn says(state: &AppState, which: impl Fn(&Piece) -> bool) -> bool {
		let talk = state.talk(AYUDANTE);
		talk.said.iter().any(|said| match &said.what {
			What::Bot { pieces } => pieces.iter().any(|piece| which(piece)),
			What::Person { .. } => false,
		})
	}

	#[gpui::test]
	fn one_is_read_whole_and_made_with_a_yes(cx: &mut TestAppContext) {
		let mut data = sample::makes_agent(SystemTime::now());
		let long = vec!["Mira las fechas."; 30].join("\n");
		let talk = data.bots.talks.get_mut(&AYUDANTE).unwrap();
		let said = Arc::make_mut(talk).said.last_mut().unwrap();
		let What::Bot { pieces } = &mut Arc::make_mut(said).what else {
			panic!("it is of the bot");
		};
		let Piece::Question(asked) = Arc::make_mut(&mut pieces[1]) else {
			panic!("it asks");
		};
		asked.agent.as_mut().unwrap().instructions.clone_from(&long);
		let mut desk = open(data, cx);
		desk.state.update(desk.cx, |state, cx| {
			state.open(Screen::Bot(AYUDANTE), cx);
		});
		desk.hear_until(|state| !state.talk(AYUDANTE).said.is_empty());
		let told = desk.cx.debug_bounds("told").expect("it can be read");
		assert!(told.size.height >= px(30. * 19.), "nothing of it is cut");

		let answers = desk.cx.debug_bounds("answers").expect("there is a yes");
		let yes = point(answers.left() + px(12.), answers.center().y);
		desk.cx.simulate_click(yes, Modifiers::none());
		desk.hear_until(|state| {
			let mut mine = state.agents.mine.iter();
			mine.any(|agent| agent.source == Source::Made && agent.manual.instructions == long)
		});
		let made = |piece: &Piece| matches!(piece, Piece::Question(asked) if is_made(asked));
		desk.hear_until(|state| says(state, made));
		assert!(desk.cx.debug_bounds("answers").is_none());
		assert!(desk.cx.debug_bounds("told").is_some(), "it is still there");
	}

	#[gpui::test]
	fn it_is_asked_for_by_talking(cx: &mut TestAppContext) {
		let mut desk = open(sample::data(SystemTime::now()), cx);
		desk.state
			.update(desk.cx, |state, cx| state.make_agent(None, cx));
		let wanted = |piece: &Piece| *piece == Piece::NewAgent { changes: None };
		desk.hear_until(|state| says(state, wanted));
		let screen = desk.state.read_with(desk.cx, |state, _| state.screen);
		assert_eq!(screen, Screen::Bot(AYUDANTE));
	}
}
