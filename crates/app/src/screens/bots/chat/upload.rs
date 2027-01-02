//! A project that goes up to the account of the person: who will see it, and how it goes.

use astreo_engine::{
	QuestionId,
	bots::{BotCommand, Did, Power, Steps},
	others::{Upload, UploadStage},
};
use astreo_ui::{ActiveTheme, IconName, icon, menu_item, select};
use gpui::{Context, Div, div, prelude::*, px};

use super::{
	project::under_way,
	talk::{Place, TalkView},
};
use crate::{screens::bots::snag, text::upload as text};

impl TalkView {
	/// Who will see the project that a question is about, which nobody else does until the person
	/// says so here. None for the other questions.
	pub(super) fn will_be_public(&self, id: QuestionId, power: Option<&Power>) -> Option<bool> {
		let is_upload = matches!(power, Some(Power::UploadProject { .. }));
		is_upload.then(|| self.publics.contains(&id))
	}

	pub(super) fn who_sees(&self, id: QuestionId, public: bool, cx: &mut Context<Self>) -> Div {
		let this = cx.entity().downgrade();
		let items = [false, true].map(|wanted| {
			let this = this.clone();
			menu_item(text::seen(wanted, cx), move |_, cx| {
				this.update(cx, |this, cx| {
					if wanted {
						this.publics.insert(id);
					} else {
						this.publics.remove(&id);
					}
					cx.notify();
				})
				.ok();
			})
			.chosen(wanted == public)
		});
		let glyph = if public {
			IconName::Globe
		} else {
			IconName::Lock
		};
		div()
			.debug_selector(|| "who-sees".into())
			.ml_auto()
			.flex()
			.items_center()
			.gap(px(8.))
			.child(icon(glyph).size(14.).color(cx.theme().text_3))
			.child(select("who-sees", text::who_sees(cx), text::seen(public, cx), cx).items(items))
	}

	/// `last` is whether nothing has been said after it.
	pub(super) fn upload(
		&mut self,
		place: Place,
		upload: &Upload,
		last: bool,
		cx: &mut Context<Self>,
	) -> Div {
		let did = upload.took.iter().map(|(step, time)| Did {
			text: text::did(*step, &upload.to, cx),
			seconds: time.as_secs_f32(),
			command: None,
			good: true,
		});
		let steps = Steps { did: did.collect() };
		let shown = div().flex().flex_col().gap(px(12.));
		match &upload.stage {
			UploadStage::Doing(_) => shown.child(under_way(&steps, text::doing(upload, cx), cx)),
			UploadStage::Done => shown
				.child(self.words(place, &text::is_there(upload, cx), cx))
				.child(self.steps(place, &steps, cx)),
			UploadStage::Failed(why) => {
				let said = text::say_trouble(upload, why, cx);
				let bot = self.bot;
				let again = said.again.map(|again| {
					let answer = again.into();
					(again, BotCommand::UploadAgain { bot, answer })
				});
				let again = again.and_then(|again| self.again("upload-again", again, last, cx));
				shown
					.when(!steps.did.is_empty(), |shown| {
						shown.child(under_way(&steps, None, cx))
					})
					.child(snag::line(said.what, said.detail, again, cx))
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{sync::Arc, time::SystemTime};

	use astreo_engine::{
		QuestionId,
		bots::{Choices, Piece, Power, Said, Talk, What},
		forge::Slug,
		others::{Upload, UploadStage, UploadTrouble},
		sample::{self, AYUDANTE, RECETARIO},
	};
	use gpui::{Modifiers, TestAppContext, point, px};

	use crate::{AppState, Screen, screens::bots::chat::project::tests::open};

	const QUESTION: QuestionId = QuestionId(7);

	fn upload(state: &AppState) -> Option<Upload> {
		let talk = state.talk(AYUDANTE);
		let pieces = talk.said.iter().flat_map(|said| match &said.what {
			What::Bot { pieces } => pieces.as_slice(),
			What::Person { .. } => &[],
		});
		let mut uploads = pieces.filter_map(|piece| match &**piece {
			Piece::Upload(upload) => Some(upload.clone()),
			_ => None,
		});
		uploads.next()
	}

	/// What is asked to the engine when the person says yes, after they press `keys` in who sees it.
	fn says_yes(keys: Option<&str>, cx: &mut TestAppContext) -> Upload {
		let now = SystemTime::now();
		let mut data = sample::data(now);
		let asked = Piece::Question(Choices {
			id: QUESTION,
			options: vec!["Sí".into(), "No".into()],
			power: Some(Power::UploadProject {
				project: RECETARIO,
				to: Slug {
					owner: "ana".into(),
					name: "recetario".into(),
				},
				public: false,
			}),
			job: None,
			bot: None,
			agent: None,
			answer: None,
		});
		let said = Said {
			at: now,
			what: What::Bot {
				pieces: vec![Arc::new(asked)],
			},
		};
		let talk = Talk {
			said: vec![Arc::new(said)],
		};
		data.bots.talks.insert(AYUDANTE, Arc::new(talk));
		let mut desk = open(data, cx);
		desk.state.update(desk.cx, |state, cx| {
			state.open(Screen::Bot(AYUDANTE), cx);
		});
		desk.hear_until(|state| !state.talk(AYUDANTE).said.is_empty());
		let who = desk.cx.debug_bounds("who-sees").expect("it can be chosen");
		if let Some(keys) = keys {
			let menu = point(who.right() - px(12.), who.center().y);
			desk.cx.simulate_click(menu, Modifiers::none());
			desk.cx.simulate_keystrokes(keys);
		}
		let answers = desk.cx.debug_bounds("answers").expect("there is a yes");
		let yes = point(answers.left() + px(12.), answers.center().y);
		desk.cx.simulate_click(yes, Modifiers::none());
		// Nothing leaves from the sample, which has no folder for its data.
		desk.hear_until(|state| upload(state).is_some_and(|upload| !upload.is_under_way()));
		desk.state
			.read_with(desk.cx, |state, _| upload(state))
			.unwrap()
	}

	#[gpui::test]
	fn nobody_else_sees_it_if_the_person_says_nothing(cx: &mut TestAppContext) {
		let upload = says_yes(None, cx);
		assert!(!upload.public);
		assert!(matches!(
			upload.stage,
			UploadStage::Failed(UploadTrouble::Git(_))
		));
	}

	#[gpui::test]
	fn everybody_sees_it_when_they_choose_it_there(cx: &mut TestAppContext) {
		assert!(says_yes(Some("down enter"), cx).public);
	}
}
