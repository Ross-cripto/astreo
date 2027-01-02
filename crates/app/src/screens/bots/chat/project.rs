//! A project that a bot adds for the person: how it goes, and what it is once it is here.

use astreo_engine::{
	Origin, ProjectId,
	bots::{BotCommand, Did, Piece, Said, Steps, What},
	others::{Adding, Fork, Stage},
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, button, card, icon, icon_button, sheen,
	tile,
};
use gpui::{App, Context, Div, div, prelude::*, px};

use super::{
	pieces::done,
	talk::{Place, TalkView},
};
use crate::{
	look,
	screens::{bots::snag, project::settings::project_settings},
	text::{adding as text, agents},
};

/// Whether a project is on its way in what was said, which says by itself what is being done.
pub(super) fn is_bringing(said: &Said) -> bool {
	match &said.what {
		What::Bot { pieces } => pieces.iter().any(|piece| match &**piece {
			Piece::Adding(adding) => adding.is_under_way(),
			Piece::Upload(upload) => upload.is_under_way(),
			_ => false,
		}),
		What::Person { .. } => false,
	}
}

/// Whether what was said begins with something the person wants.
pub(super) fn is_beginning(said: &Said) -> bool {
	let What::Bot { pieces } = &said.what else {
		return false;
	};
	let first = pieces.first().map(|piece| &**piece);
	matches!(first, Some(Piece::NewProject | Piece::NewAgent { .. }))
}

/// What is done of something, and what is being done now.
pub(super) fn under_way(steps: &Steps, now: Option<String>, cx: &App) -> Div {
	let now = now.map(|now| {
		div()
			.flex()
			.items_center()
			.min_h(px(26.))
			// Under the words of what is done, which have a mark before.
			.when(!steps.did.is_empty(), |now| now.pl(px(22.)))
			.text_color(cx.theme().text_3)
			.child(sheen(div().truncate().child(now)))
	});
	let did = steps.did.iter().map(|did| done(did, cx));
	div().max_w(px(620.)).children(did).children(now)
}

impl TalkView {
	/// What it is about from here on, when what was said begins with something the person wants.
	pub(super) fn begins(&self, said: &Said, cx: &App) -> Option<Div> {
		let What::Bot { pieces } = &said.what else {
			return None;
		};
		let (glyph, about) = match &**pieces.first()? {
			Piece::NewProject => (IconName::Plus, text::new_project(cx).to_owned()),
			Piece::NewAgent { changes: None } => (IconName::Plus, agents::new_agent(cx).to_owned()),
			Piece::NewAgent { changes: Some(id) } => (IconName::Swap, self.agent_name(*id, cx)?),
			_ => return None,
		};
		Some(
			div()
				.flex()
				.items_center()
				.justify_center()
				.gap(px(5.))
				.mb(px(16.))
				.type_size(12., 18.)
				.text_color(cx.theme().text_2)
				.child(icon(glyph).size(13.))
				.child(about),
		)
	}

	/// The button that tries something again, when it is the last thing that was said.
	pub(super) fn again(
		&self,
		id: &'static str,
		(words, command): (&'static str, BotCommand),
		last: bool,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		let button = (last && !self.is_working(cx)).then(|| button(id, words))?;
		let button = button.on_click(cx.listener(move |this, _, _, cx| {
			this.state.read(cx).send_bots(command.clone());
		}));
		Some(div().debug_selector(|| id.into()).child(button))
	}

	/// `last` is whether nothing has been said after it.
	pub(super) fn adding(
		&self,
		place: Place,
		adding: &Adding,
		last: bool,
		cx: &mut Context<Self>,
	) -> Div {
		let did = adding.took.iter().map(|took| Did {
			text: text::did(took.step, &adding.fork, cx).into(),
			seconds: took.time.as_secs_f32(),
			command: took.command.clone(),
			good: true,
		});
		let steps = Steps { did: did.collect() };
		let shown = div().flex().flex_col().gap(px(12.));
		match &adding.stage {
			Stage::Looking | Stage::Doing(_) => {
				shown.child(under_way(&steps, text::doing(adding, cx), cx))
			}
			Stage::Added(project) => {
				let about = match adding.fork {
					Fork::Own => None,
					Fork::Private => Some(text::only_read(cx)),
					Fork::Not => Some(text::nothing_sent_yet(cx)),
					Fork::Known | Fork::In(_) => Some(text::nothing_sent(cx)),
				};
				let steps = (!steps.did.is_empty()).then(|| self.steps(place, &steps, cx));
				shown
					.child(
						div()
							.max_w(px(620.))
							.type_size(14., 21.)
							.child(text::is_here(cx)),
					)
					.children(steps)
					.children(self.project(*project, about, cx))
			}
			Stage::Failed(why) => {
				let said = text::say_trouble(adding, why, cx);
				let bot = self.bot;
				let again = said.again.map(|again| {
					let answer = again.into();
					(again, BotCommand::BringAgain { bot, answer })
				});
				let again = again.and_then(|again| self.again("bring-again", again, last, cx));
				shown
					.when(!steps.did.is_empty(), |shown| {
						shown.child(under_way(&steps, None, cx))
					})
					.child(snag::line(said.what, said.detail, again, cx))
			}
		}
	}

	/// What a project is, once there is one. Without `about` it says where it is.
	pub(super) fn project(
		&self,
		id: ProjectId,
		about: Option<&str>,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		let theme = cx.theme();
		let project = self.state.read(cx).world.project(id)?.clone();
		let mark = |glyph, words| {
			div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(5.))
				.h(px(20.))
				.px(px(7.))
				.rounded(px(6.))
				.bg(theme.fill_2)
				.small()
				.text_color(theme.text_2)
				.child(icon(glyph).size(12.))
				.child(words)
		};
		let marks = match project.origin {
			Origin::Own => vec![mark(IconName::Folder, text::yours(cx))],
			Origin::Others => vec![
				mark(IconName::PullRequest, text::of_others(cx)),
				mark(IconName::Box, text::boxed(cx)),
			],
		};
		let about = about.map_or_else(|| project.path.display().to_string(), Into::into);
		let name = div()
			.flex()
			.items_center()
			.gap(px(8.))
			.child(
				div()
					.min_w_0()
					.truncate()
					.type_size(15., 20.)
					.weight(600.)
					.child(project.name.clone()),
			)
			.children(marks);
		let change = icon_button("change-project", IconName::Pencil, text::change(cx))
			.size(28., 13.)
			.radius(6.)
			.hint(HintSide::Above, HintAlign::Right);
		Some(
			card(cx)
				.flex()
				.items_center()
				.gap(px(13.))
				.max_w(px(680.))
				.rounded(px(10.))
				.pt(px(13.))
				.pb(px(13.))
				.pl(px(14.))
				.pr(px(10.))
				.child(tile(look::tile(project.look), 38.))
				.child(
					div().flex_1().min_w_0().child(name).child(
						div()
							.mt(px(2.))
							.truncate()
							.line_height(px(18.))
							.text_color(theme.text_3)
							.child(about),
					),
				)
				.child(project_settings(&self.state, id).button(change)),
		)
	}
}

#[cfg(test)]
pub(super) mod tests {
	use std::{
		sync::Arc,
		time::{Duration, Instant, SystemTime},
	};

	use astreo_engine::{
		BotState, Data, Engine, Update,
		others::{AddStep, AddTrouble, Unfit},
		sample::{self, AYUDANTE},
	};
	use async_channel::Receiver;
	use gpui::{Entity, TestAppContext, VisualTestContext};

	use super::*;
	use crate::{AppState, Screen, Workspace};

	pub(in crate::screens::bots::chat) struct Desk<'a> {
		pub state: Entity<AppState>,
		updates: Receiver<Update>,
		pub cx: &'a mut VisualTestContext,
	}

	pub(in crate::screens::bots::chat) fn open(data: Data, cx: &mut TestAppContext) -> Desk<'_> {
		cx.update(crate::prepare);
		let (engine, updates) = Engine::start(data);
		let state = cx.new(|cx| AppState::new(engine, cx));
		let (_, cx) = {
			let state = state.clone();
			cx.add_window_view(|window, cx| Workspace::new(state, window, cx))
		};
		let mut desk = Desk { state, updates, cx };
		desk.hear_until(|state| state.helper().is_some());
		desk
	}

	impl Desk<'_> {
		#[track_caller]
		pub fn hear_until(&mut self, is_so: impl Fn(&AppState) -> bool) {
			let end = Instant::now() + Duration::from_secs(10);
			while !self.state.read_with(self.cx, |state, _| is_so(state)) {
				assert!(Instant::now() < end, "it never happened");
				match self.updates.try_recv() {
					Ok(update) => self
						.state
						.update(self.cx, |state, cx| state.apply(update, cx)),
					Err(_) => std::thread::sleep(Duration::from_millis(1)),
				}
			}
			self.cx.run_until_parked();
		}
	}

	#[gpui::test]
	fn a_project_is_added_by_talking(cx: &mut TestAppContext) {
		let mut desk = open(sample::data(SystemTime::now()), cx);
		desk.state
			.update(desk.cx, |state, cx| state.add_project(cx));
		let asks_which = |state: &AppState| {
			let talk = state.talk(AYUDANTE);
			talk.said.last().is_some_and(|said| is_beginning(said))
		};
		desk.hear_until(asks_which);
		let screen = desk.state.read_with(desk.cx, |state, _| state.screen);
		assert_eq!(screen, Screen::Bot(AYUDANTE));
	}

	#[gpui::test]
	fn what_could_not_be_brought_can_be_tried_again_when_that_can_change_it(
		cx: &mut TestAppContext,
	) {
		let now = SystemTime::now();
		let mut desk = open(sample::adds_others(now), cx);
		desk.state.update(desk.cx, |state, cx| {
			state.open(Screen::Bot(AYUDANTE), cx);
		});
		let talk = |state: &AppState| state.talk(AYUDANTE);
		desk.hear_until(|state| !talk(state).said.is_empty());
		let before = desk.state.read_with(desk.cx, |state, _| talk(state));
		let What::Bot { pieces } = &before.said[4].what else {
			panic!("it is of the bot");
		};
		let Piece::Adding(added) = &*pieces[0] else {
			panic!("it is the project");
		};
		let world = desk
			.state
			.read_with(desk.cx, |state, _| state.world.clone());
		let mut shows = |stage: Stage, works: bool| {
			let mut talk = (*before).clone();
			Arc::make_mut(&mut talk.said[4]).what = What::Bot {
				pieces: vec![Arc::new(Piece::Adding(Adding {
					stage,
					..added.clone()
				}))],
			};
			let mut world = (*world).clone();
			if works {
				Arc::make_mut(&mut world.bots[0]).state = BotState::Working;
			}
			desk.state.update(desk.cx, |state, cx| {
				state.apply(Update::World(world.into()), cx);
				state.apply(Update::Talk(AYUDANTE, talk.into()), cx);
			});
			desk.cx.run_until_parked();
			desk.cx.debug_bounds("bring-again").is_some()
		};
		let failed = Stage::Failed;
		assert!(shows(failed(AddTrouble::Cut), false));
		assert!(!shows(failed(AddTrouble::Cut), true));
		assert!(shows(failed(AddTrouble::NoCopy), false));
		assert!(!shows(failed(AddTrouble::Unfit(Unfit::Archived)), false));
		assert!(!shows(Stage::Doing(AddStep::Bring), true));
		assert!(!shows(added.stage.clone(), false));
	}
}
