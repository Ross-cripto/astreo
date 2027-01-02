//! A project that the person asked a bot to bring, or to send to their account: their yes to it, and how
//! it goes, which is seen in that conversation from then on.

use std::{sync::Arc, time::SystemTime};

use super::{Choices, Piece, Power, Said, What, Why, state::change_pieces};
use crate::{
	BotId, ProjectId, QuestionId,
	engine::State,
	forge::Slug,
	others::{AddTrouble, Adding, Fork, Stage, Upload, UploadStage, UploadTrouble, is_yes},
};

fn adding(piece: &Piece) -> Option<&Adding> {
	match piece {
		Piece::Adding(adding) => Some(adding),
		_ => None,
	}
}

fn upload(piece: &Piece) -> Option<&Upload> {
	match piece {
		Piece::Upload(upload) => Some(upload),
		_ => None,
	}
}

/// What only a plain yes of the person does.
fn needs_plain_yes(asked: &Choices) -> bool {
	matches!(
		asked.power,
		Some(Power::BringProject { .. } | Power::UploadProject { .. })
	)
}

fn pieces(said: &Said) -> &[Arc<Piece>] {
	match &said.what {
		What::Bot { pieces } => pieces,
		What::Person { .. } => &[],
	}
}

/// Whether the person said yes to a question. What others can see needs words that mean nothing else,
/// whatever the bot wrote in its answers.
pub(super) fn says_yes(asked: &Choices, answer: &str) -> bool {
	if needs_plain_yes(asked) {
		is_yes(answer) == Some(true)
	} else {
		asked.options.first().is_some_and(|yes| yes == answer)
	}
}

/// Nobody goes on with what was on its way when Astreo was closed.
pub(super) fn cut_short(said: &mut [Arc<Said>]) {
	let is_left = |piece: &Arc<Piece>| {
		adding(piece).is_some_and(Adding::is_under_way)
			|| upload(piece).is_some_and(Upload::is_under_way)
	};
	for said in said.iter_mut().filter(|it| pieces(it).iter().any(is_left)) {
		change_pieces(said, |piece| match piece {
			Piece::Adding(adding) if adding.is_under_way() => {
				adding.stage = Stage::Failed(AddTrouble::Cut);
			}
			Piece::Upload(upload) if upload.is_under_way() => {
				upload.stage = UploadStage::Failed(UploadTrouble::Cut);
			}
			_ => {}
		});
	}
}

fn asks_which(said: &Said) -> bool {
	let first = pieces(said).first();
	first.is_some_and(|piece| **piece == Piece::NewProject)
}

impl State {
	/// Whether the person is answering which project they want to add.
	pub(crate) fn tells_which_project(&self, bot: BotId) -> bool {
		let Some(talk) = self.data.bots.talks.get(&bot) else {
			return false;
		};
		let mut before = talk.said.iter().rev();
		before.any(|said| matches!(said.what, What::Person { .. }))
			&& before.next().is_some_and(|said| asks_which(said))
	}

	pub(super) fn ask_which_project(&mut self, bot: BotId, hello: String, now: SystemTime) {
		if !self.inside(bot).helper || !self.load_talk(bot) {
			return;
		}
		let talk = self.data.bots.talks.get(&bot);
		if talk
			.and_then(|talk| talk.said.last())
			.is_some_and(|last| asks_which(last))
		{
			return;
		}
		self.change_bot(bot, |bot| bot.last.clone_from(&hello));
		let pieces = [Piece::NewProject, Piece::Text(hello)];
		let pieces = pieces.map(Arc::new).into();
		self.change_talk(bot, |said| {
			said.push(Arc::new(Said {
				at: now,
				what: What::Bot { pieces },
			}));
		});
	}

	/// The question about a project that the person answers by writing, when it is the last thing that
	/// was said and what they write is a plain yes or no.
	pub(super) fn answered_in_words(&mut self, bot: BotId, text: &str) -> Option<QuestionId> {
		is_yes(text)?;
		self.load_talk(bot);
		let last = self.data.bots.talks.get(&bot)?.said.last()?;
		pieces(last).iter().find_map(|piece| match &**piece {
			Piece::Question(asked) if asked.answer.is_none() => {
				needs_plain_yes(asked).then_some(asked.id)
			}
			_ => None,
		})
	}

	/// Begins to bring a project because the person just said so, under what they said.
	pub(super) fn bring_as_said(&mut self, bot: BotId, project: Slug, fork: Fork, at: SystemTime) {
		if !self.inside(bot).helper {
			return;
		}
		let piece = Piece::Adding(Adding::new(project.clone(), fork.clone()));
		self.show_apart(bot, piece, at);
		self.add_theirs(project, fork);
	}

	fn show_apart(&mut self, bot: BotId, piece: Piece, at: SystemTime) {
		let pieces = vec![Arc::new(piece)];
		self.change_talk(bot, |said| {
			said.push(Arc::new(Said {
				at,
				what: What::Bot { pieces },
			}));
		});
	}

	/// Begins to upload a project because the person just said so, under what they said.
	pub(super) fn upload_as_said(&mut self, bot: BotId, upload: Upload, at: SystemTime) {
		if !self.inside(bot).helper || self.is_uploading(upload.project) {
			return;
		}
		let upload = upload.again();
		self.show_apart(bot, Piece::Upload(upload.clone()), at);
		self.upload(upload);
	}

	/// The person chose in a question that everybody will see the project.
	pub(super) fn will_be_public(&mut self, bot: BotId, id: QuestionId) {
		self.change_talk(bot, |said| {
			for said in said.iter_mut().filter(|said| said.waits() == Some(id)) {
				change_pieces(said, |piece| {
					if let Piece::Question(asked) = piece
						&& let Some(Power::UploadProject { public, .. }) = &mut asked.power
					{
						*public = true;
					}
				});
			}
		});
	}

	/// The project that could not be uploaded, if it is the last one that was tried.
	pub(super) fn failed_to_upload(&mut self, bot: BotId) -> Option<Upload> {
		self.load_talk(bot);
		let said = &self.data.bots.talks.get(&bot)?.said;
		let mut all = said.iter().rev().flat_map(|said| pieces(said).iter().rev());
		let last = all.find_map(|piece| upload(piece))?;
		matches!(last.stage, UploadStage::Failed(_)).then(|| last.clone())
	}

	/// How a project goes that the person said yes to just before this turn.
	pub(crate) fn uploads_in_turn(&self, bot: BotId, project: ProjectId) -> Option<&Upload> {
		let turn = self.bots.turns.get(&bot)?;
		let mut all = turn.pieces.iter().rev().filter_map(|piece| upload(piece));
		all.find(|upload| upload.project == project)
	}

	/// The same in the middle of what a bot is saying, for what makes nothing that others can see.
	pub(crate) fn bring_in_turn(&mut self, bot: BotId, project: Slug, fork: Fork) {
		if !self.inside(bot).helper || matches!(fork, Fork::In(_)) {
			return;
		}
		let piece = Piece::Adding(Adding::new(project.clone(), fork.clone()));
		self.add_piece(bot, piece, SystemTime::now());
		self.add_theirs(project, fork);
	}

	/// What is brought is only for the conversation with the one that comes with Astreo.
	pub(super) fn stop_bringing(&self, bot: BotId) {
		if self.inside(bot).helper {
			self.stop_adding();
		}
	}

	/// The project that could not be brought, which the person wants to try again as they wanted it.
	pub(super) fn failed_to_bring(&mut self, bot: BotId) -> Option<(Slug, Fork)> {
		self.load_talk(bot);
		let said = &self.data.bots.talks.get(&bot)?.said;
		let mut all = said.iter().rev().flat_map(|said| pieces(said).iter().rev());
		let last = all.find_map(|piece| adding(piece))?;
		matches!(last.stage, Stage::Failed(_)).then(|| (last.project.clone(), last.fork.clone()))
	}

	/// How a project goes that a bot brings in its turn.
	pub(crate) fn brings_in_turn(&self, bot: BotId, project: &Slug) -> Option<&Adding> {
		let turn = self.bots.turns.get(&bot)?;
		let mut all = turn.pieces.iter().rev().filter_map(|piece| adding(piece));
		all.find(|adding| adding.project.is(project))
	}

	/// Where a turn goes on when a project is being brought for it: under its steps, and not apart.
	pub(super) fn goes_on_at(&self, bot: BotId, why: &Why) -> Option<(usize, Vec<Arc<Piece>>)> {
		let said = &self.data.bots.talks.get(&bot)?.said;
		let last = pieces(said.last()?);
		let shown = last.last()?;
		let goes_on = *why == Why::Person && (adding(shown).is_some() || upload(shown).is_some());
		goes_on.then(|| (said.len() - 1, last.to_vec()))
	}

	/// Shows how a project goes where the person asked for it.
	pub(crate) fn show_adding(&mut self, now: &Adding) {
		self.show_again(Piece::Adding(now.clone()), |piece| {
			adding(piece).is_some_and(|it| it.project.is(&now.project))
		});
	}

	pub(crate) fn show_upload(&mut self, now: &Upload) {
		self.show_again(Piece::Upload(now.clone()), |piece| {
			upload(piece).is_some_and(|it| it.project == now.project)
		});
	}

	/// Puts it where the last one like it is, in the conversation with the one that comes with Astreo.
	fn show_again(&mut self, piece: Piece, is_it: impl Fn(&Arc<Piece>) -> bool) {
		let insides = self.data.bots.insides.iter();
		let Some(bot) = insides
			.filter(|(_, it)| it.helper)
			.map(|(bot, _)| *bot)
			.next()
		else {
			return;
		};
		let piece = Arc::new(piece);
		if let Some(turn) = self.bots.turns.get_mut(&bot)
			&& let Some(shown) = turn.pieces.iter_mut().rfind(|piece| is_it(piece))
		{
			*shown = piece;
			return self.write_turn(bot, SystemTime::now());
		}
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot);
		let place = talk.and_then(|talk| {
			let holds = |said: &Arc<Said>| pieces(said).iter().any(&is_it);
			talk.said.iter().rposition(holds)
		});
		let Some(place) = place else {
			return;
		};
		self.change_talk(bot, |said| {
			if let What::Bot { pieces } = &mut Arc::make_mut(&mut said[place]).what
				&& let Some(shown) = pieces.iter_mut().rfind(|piece| is_it(piece))
			{
				*shown = piece;
			}
		});
	}
}
