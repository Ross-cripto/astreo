//! A project of others that the person asked a bot for: their yes to it, and how it goes, which is seen
//! in that conversation from then on.

use std::{sync::Arc, time::SystemTime};

use super::{Choices, Piece, Power, Said, What, Why, state::change_pieces};
use crate::{
	BotId, QuestionId,
	engine::State,
	forge::Slug,
	others::{AddTrouble, Adding, Fork, Stage, is_yes},
};

fn adding(piece: &Piece) -> Option<&Adding> {
	match piece {
		Piece::Adding(adding) => Some(adding),
		_ => None,
	}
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
	match asked.power {
		Some(Power::BringProject { .. }) => is_yes(answer) == Some(true),
		_ => asked.options.first().is_some_and(|yes| yes == answer),
	}
}

/// Nobody brings what was on its way when Astreo was closed.
pub(super) fn cut_short(said: &mut [Arc<Said>]) {
	let is_left = |piece: &Arc<Piece>| adding(piece).is_some_and(Adding::is_under_way);
	for said in said.iter_mut().filter(|it| pieces(it).iter().any(is_left)) {
		change_pieces(said, |piece| {
			if let Piece::Adding(adding) = piece
				&& adding.is_under_way()
			{
				adding.stage = Stage::Failed(AddTrouble::Cut);
			}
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
				matches!(asked.power, Some(Power::BringProject { .. })).then_some(asked.id)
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
		let pieces = vec![Arc::new(piece)];
		self.change_talk(bot, |said| {
			said.push(Arc::new(Said {
				at,
				what: What::Bot { pieces },
			}));
		});
		self.add_theirs(project, fork);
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
		let goes_on = *why == Why::Person && adding(last.last()?).is_some();
		goes_on.then(|| (said.len() - 1, last.to_vec()))
	}

	/// Shows how a project goes where the person asked for it.
	pub(crate) fn show_adding(&mut self, now: &Adding) {
		let is_it =
			|piece: &Arc<Piece>| adding(piece).is_some_and(|it| it.project.is(&now.project));
		let insides = self.data.bots.insides.iter();
		let Some(bot) = insides
			.filter(|(_, it)| it.helper)
			.map(|(bot, _)| *bot)
			.next()
		else {
			return;
		};
		let piece = Arc::new(Piece::Adding(now.clone()));
		if let Some(turn) = self.bots.turns.get_mut(&bot)
			&& let Some(shown) = turn.pieces.iter_mut().rfind(|piece| is_it(piece))
		{
			*shown = piece;
			return self.write_turn(bot, SystemTime::now());
		}
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot);
		let place = talk.and_then(|talk| {
			let holds = |said: &Arc<Said>| pieces(said).iter().any(is_it);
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
