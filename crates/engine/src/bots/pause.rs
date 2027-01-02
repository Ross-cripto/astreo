//! A bot that the person leaves without work for a while. Only the person wakes it.

use std::{sync::Arc, time::SystemTime};

use super::{BotCommand, Why, state::next};
use crate::{BotId, BotState, engine::State};

impl State {
	/// Pauses a bot from outside of it, so what it is at ends too.
	pub(crate) fn pause_bot(&mut self, bot: BotId) {
		if self.inside(bot).paused {
			return;
		}
		self.rest_bot(bot);
		self.handle_bots(BotCommand::Stop(bot));
	}

	/// Pauses a bot once it ends what it is saying.
	pub(crate) fn rest_bot(&mut self, bot: BotId) {
		self.change_inside(bot, |inside| {
			inside.paused = true;
			for job in &mut inside.jobs {
				Arc::make_mut(job).next = None;
			}
		});
		// What the person wrote is still to be answered, and wakes it.
		let later = self.bots.later(bot);
		let (keep, left): (Vec<_>, Vec<_>) =
			(later.drain(..)).partition(|later| later.why == Why::Person);
		later.extend(keep);
		for left in left {
			if let Why::Bot(asker) = left.why {
				self.give_turn(asker, Why::Answer(bot), "".into());
			}
		}
		self.change_queued(bot);
		self.set_clock();
		self.keep_paused();
	}

	/// What came due while it was paused is not done: each of its tasks goes on with its next time.
	pub(crate) fn wake_bot(&mut self, bot: BotId, now: SystemTime) {
		if !self.inside(bot).paused {
			return;
		}
		self.change_inside(bot, |inside| {
			inside.paused = false;
			for job in &mut inside.jobs {
				let job = Arc::make_mut(job);
				job.next = job.on.then(|| next(job, now)).flatten();
			}
		});
		let state = match &self.inside(bot).brings {
			Some(brings) if brings.question.is_some() => BotState::Waiting,
			Some(_) => BotState::News,
			None => BotState::Calm,
		};
		self.change_bot(bot, |bot| {
			if bot.state == BotState::Paused {
				bot.state = state;
			}
		});
		self.set_clock();
	}

	/// How a paused bot is once it ends something, whatever came of it.
	pub(super) fn keep_paused(&mut self) {
		let bots = self.data.world.bots.iter();
		let paused = bots.filter(|bot| {
			bot.state != BotState::Paused
				&& self.inside(bot.id).paused
				&& !self.bots.turns.contains_key(&bot.id)
		});
		for bot in paused.map(|bot| bot.id).collect::<Vec<_>>() {
			self.change_bot(bot, |bot| bot.state = BotState::Paused);
		}
	}
}
