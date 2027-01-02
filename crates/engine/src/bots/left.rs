//! What a bot was doing or had waiting when Astreo was closed. A task of its own that had not begun is
//! done, and all the rest is told in its conversation, where the person can have it done again.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::{
	Snag, Why,
	bring::was_cut,
	state::{Later, With},
	words::first_sentence,
};
use crate::{
	BotId, ProjectId, Written,
	engine::State,
	reach::{Found, hand},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Left {
	bot: BotId,
	/// It was said where the harness of this project is made.
	#[serde(default)]
	harness: Option<ProjectId>,
	at: At,
	why: Why,
	text: Written,
	#[serde(default)]
	with: With,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum At {
	Waits,
	Begun,
	Failed(Snag),
}

/// Which ones there are and how far each got, to know whether they have to be written again.
pub(super) type Marks = Vec<(i64, u64, usize)>;

impl State {
	pub(super) fn left_marks(&self) -> Marks {
		let bots = &self.bots;
		let now = bots.turns.iter().map(|(bot, now)| (bot.0, now.number, 0));
		let later = (bots.later.iter())
			.flat_map(|(bot, later)| later.iter().map(|it| (bot.0, it.number, 1)));
		let failed = (bots.failed.iter())
			.flat_map(|(bot, (failed, _))| failed.iter().map(|it| (bot.0, it.number, 2)));
		let harness = bots.in_harness.iter().filter_map(|(project, harness)| {
			let (number, waits) = harness.mark()?;
			Some((-project.0, number, waits))
		});
		now.chain(later).chain(failed).chain(harness).collect()
	}

	pub(super) fn left(&self) -> Vec<Left> {
		let bots = &self.bots;
		let left = |bot: &BotId, at, it: &Later| Left {
			bot: *bot,
			harness: None,
			at,
			why: it.why.clone(),
			text: it.text.clone(),
			with: it.with.clone(),
		};
		let now = bots.turns.iter().map(|(bot, now)| Left {
			bot: *bot,
			harness: None,
			at: At::Begun,
			why: now.why.clone(),
			text: now.text.clone(),
			with: now.with.clone(),
		});
		let later = (bots.later.iter())
			.flat_map(|(bot, later)| later.iter().map(move |it| left(bot, At::Waits, it)));
		let failed = bots.failed.iter().flat_map(|(bot, (failed, why))| {
			let at = move || At::Failed(why.clone());
			failed.iter().map(move |it| left(bot, at(), it))
		});
		let harness = bots.in_harness.iter().flat_map(|(project, harness)| {
			harness.left().map(|(text, failed)| Left {
				bot: BotId(0),
				harness: Some(*project),
				at: failed.map_or(At::Begun, At::Failed),
				why: Why::Person,
				text,
				with: With::default(),
			})
		});
		now.chain(failed).chain(later).chain(harness).collect()
	}

	pub(super) fn take_up(&mut self, left: Vec<Left>, now: SystemTime) {
		for left in left {
			let begun = !matches!((&left.at, &left.why), (At::Waits, Why::Job(_)));
			let why = match &left.at {
				At::Waits | At::Begun => Snag::Cut,
				At::Failed(why) => why.clone(),
			};
			if let Some(project) = left.harness {
				self.take_up_in_harness(project, left.text, why);
				continue;
			}
			let Some((bot, later)) = self.asked_first(left.bot, left.why, left.text, left.with)
			else {
				continue;
			};
			match left.at {
				At::Failed(_) => self.bots.keep_failed(bot, later, why),
				_ if begun => self.tell_cut(bot, later, now),
				_ if self.inside(bot).paused => {}
				_ => self.bots.later.entry(bot).or_default().push_back(later),
			}
		}
	}

	/// Whose it was and what began it: between two bots, it is of the one that the person knows of.
	fn asked_first(
		&mut self,
		bot: BotId,
		why: Why,
		text: Written,
		with: With,
	) -> Option<(BotId, Later)> {
		self.data.world.bot(bot)?;
		let job = match &with.goes_on {
			Some(with) => with.job,
			None => with.job,
		};
		match (why, job) {
			(Why::Bot(asker), None) => {
				self.data.world.bot(asker)?;
				Some((asker, self.last_asked(asker)?))
			}
			(Why::Browser, None) => Some((bot, self.last_asked(bot)?)),
			(why, None) => Some((bot, self.bots.later_of(why, text, with))),
			(why, Some(job)) => {
				let bot = match why {
					Why::Bot(asker) => asker,
					_ => bot,
				};
				self.data.world.bot(bot)?;
				let acted = with.acted;
				let (why, text, with) = self.job_turn(bot, job)?;
				Some((bot, self.bots.later_of(why, text, With { acted, ..with })))
			}
		}
	}

	/// As if it had begun and could not end.
	fn tell_cut(&mut self, bot: BotId, later: Later, now: SystemTime) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot);
		// What it was bringing already says so, and has how to do it again.
		if later.why == Why::Person
			&& talk.is_some_and(|talk| talk.said.last().is_some_and(|it| was_cut(it)))
		{
			return;
		}
		let words = first_sentence(&hand(&later.text, |_| Found::Named).text);
		self.change_bot(bot, |bot| {
			if bot.last.is_empty() {
				bot.last = words;
			}
		});
		self.set_turn(bot, later);
		self.fail_turn(bot, Snag::Cut, String::new(), now);
	}
}
