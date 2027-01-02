//! Taking back what a bot may do. It holds from that moment, also for what it is in the middle of.
//!
//! A bot does it for the person who says so, and then it only goes down. By hand, the person can also
//! have asked about what was not its thing.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{
	Ability, Deed, Inside, Leave, Piece, Power, Verdict, ability::is_never, state::change_pieces,
};
use crate::{BotId, BotState, ProjectId, QuestionId, World, engine::State};

/// What a bot says that is not its thing. A longer list would be read by nobody.
pub(crate) const MOST_NEVER: usize = 3;

/// What is left of something that a bot did by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hold {
	/// It asks each time.
	Ask,
	Never,
}

impl From<Hold> for Leave {
	fn from(hold: Hold) -> Self {
		match hold {
			Hold::Ask => Self::Ask,
			Hold::Never => Self::Never,
		}
	}
}

/// A line of what a bot can and can't do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
	Power(Power),
	/// One that is only said to the bot, by its words.
	Said(String),
}

impl Leave {
	fn is_over(self, hold: Hold) -> bool {
		match self {
			Self::Given { .. } => true,
			Self::Ask => hold == Hold::Never,
			Self::Never => false,
		}
	}
}

impl Inside {
	/// What it may do, with what nobody has to say: the one that comes with Astreo is there to help
	/// with all the projects, so it reads them, and opens tasks asking each time, until the person
	/// says otherwise.
	pub fn all_abilities(&self) -> Vec<Ability> {
		let mut all = self.abilities.clone();
		if self.helper {
			let given = Leave::Given {
				since: self.made_at,
				per_day: None,
			};
			for (deed, leave) in [(Deed::Read, given), (Deed::OpenTasks, Leave::Ask)] {
				let power = Some(Power::Everywhere { deed });
				if !self.abilities.iter().any(|known| known.power == power) {
					all.push(Ability::new("", power, leave));
				}
			}
		}
		all
	}

	/// Leaves it with no more than `hold` of something, and never with more than it had.
	fn lower(&mut self, power: &Power, hold: Hold, now: SystemTime) {
		let had = self.all_abilities();
		if !is_never(&had, power) {
			for known in self.abilities.iter_mut().filter(|it| it.covered_by(power)) {
				if known.leave.is_over(hold) {
					*known = Ability::new("", known.power.take(), hold.into());
				}
			}
			let wider = had
				.iter()
				.any(|known| known.covers(power) && known.leave.is_over(hold));
			let same = |known: &Ability| known.power.as_ref() == Some(power);
			// A site that the person names needs nothing else, until they want to be asked.
			let less = wider || hold == Hold::Never || matches!(power, Power::Browse { .. });
			if !self.abilities.iter().any(same) && less {
				let power = Some(power.clone());
				self.abilities.push(Ability::new("", power, hold.into()));
			}
			let everywhere = matches!(power, Power::Everywhere { .. });
			if everywhere && let Some(all) = self.abilities.iter().find(|known| same(known)) {
				let all = all.leave;
				// Of one of them it is only worth saying what is less than of all.
				self.abilities.retain(|one| {
					let less = all == Leave::Ask && one.leave == Leave::Never;
					same(one) || !one.covered_by(power) || less
				});
			}
		}
		self.taken.retain(|(taken, _)| !power.covers(taken));
		self.taken.push((power.clone(), now));
		if let Some(browser) = &mut self.browser
			&& power.deed() == Some(Deed::Browse)
		{
			browser.left_in = None;
		}
	}

	/// What a bot says that is not its thing while the person makes it, in place of what it said
	/// before. What the person took back by hand stays.
	pub(super) fn leave_out(&mut self, never: Vec<Ability>, now: SystemTime) {
		if never.is_empty() {
			return;
		}
		self.abilities
			.retain(|known| known.leave != Leave::Never || known.text.is_empty());
		for said in never.into_iter().take(MOST_NEVER) {
			if let Some(power) = &said.power {
				self.lower(power, Hold::Never, now);
				self.abilities.retain(|known| known.power != said.power);
			}
			self.abilities.push(Ability {
				leave: Leave::Never,
				..said
			});
		}
	}

	/// The last time that the person took it back. What was let before that lets nothing.
	pub(crate) fn taken_at(&self, power: &Power) -> Option<SystemTime> {
		let about = self.taken.iter().filter(|(taken, _)| taken.covers(power));
		about.map(|(_, at)| *at).max()
	}
}

impl Ability {
	fn covered_by(&self, power: &Power) -> bool {
		(self.power.as_ref()).is_some_and(|known| power.covers(known))
	}
}

/// The projects that these talk about, without the ones that are not its thing.
pub(crate) fn projects_of(abilities: &[Ability], world: &World) -> Vec<ProjectId> {
	let mut projects: Vec<ProjectId> = Vec::new();
	for ability in abilities.iter().filter(|it| it.leave != Leave::Never) {
		let all = match ability.power {
			Some(Power::Everywhere { deed }) if deed != Deed::Browse => &world.projects[..],
			_ => &[],
		};
		let one = ability.power.as_ref().and_then(Power::project);
		for project in one.into_iter().chain(all.iter().map(|project| project.id)) {
			if !projects.contains(&project) {
				projects.push(project);
			}
		}
	}
	projects
}

impl State {
	/// The person says in the window how much is left of something.
	pub(super) fn hold_ability(&mut self, bot: BotId, what: &Held, hold: Hold, now: SystemTime) {
		let power = match what {
			Held::Power(power) => power,
			Held::Said(words) => {
				return self.change_inside(bot, |inside| {
					let said = inside.abilities.iter_mut();
					for known in said.filter(|it| it.power.is_none() && it.text == *words) {
						known.leave = hold.into();
					}
				});
			}
		};
		let mut asks_again = false;
		if hold == Hold::Ask {
			self.change_inside(bot, |inside| {
				let same = (inside.abilities.iter_mut())
					.filter(|it| it.power.as_ref() == Some(power) && it.leave == Leave::Never);
				for known in same {
					known.leave = Leave::Ask;
					asks_again = true;
				}
			});
		}
		if !asks_again {
			self.take_back(bot, power, hold, now);
		}
	}

	/// Leaves a bot with no more than `hold` of something, and says whether it is less than it had.
	pub(crate) fn take_back(
		&mut self,
		bot: BotId,
		power: &Power,
		hold: Hold,
		now: SystemTime,
	) -> bool {
		let before = self.inside(bot);
		self.change_inside(bot, |inside| inside.lower(power, hold, now));
		self.bots.forget_once(bot, power);
		self.close_asked(bot, power, hold);
		// From now on, a site that is only named is not enough.
		let sites = power.deed() == Some(Deed::Browse) && before.taken_at(power).is_none();
		sites || self.inside(bot).abilities != before.abilities
	}

	/// What it was asking about is no longer there to be given.
	fn close_asked(&mut self, bot: BotId, power: &Power, hold: Hold) {
		self.load_talk(bot);
		let about = |asked: &Power| power.covers(asked) || asked.covers(power);
		let closes = |piece: &Piece| match piece {
			// One time is what it may still ask for.
			Piece::Question(asked) if asked.answer.is_none() && hold == Hold::Never => {
				asked.power.as_ref().is_some_and(about).then_some(asked.id)
			}
			Piece::Wants(asked) if asked.given.is_none() => {
				let mut all = std::iter::once(&asked.power).chain(&asked.also);
				all.any(about).then_some(asked.id)
			}
			_ => None,
		};
		let mut closed: Vec<QuestionId> = Vec::new();
		let mut close = |piece: &mut Piece| {
			let Some(id) = closes(piece) else {
				return;
			};
			closed.push(id);
			match piece {
				Piece::Question(asked) => asked.answer = Some(String::new()),
				Piece::Wants(asked) => asked.given = Some(false),
				_ => {}
			}
		};
		// What it has just asked is still being said.
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			for piece in &mut turn.pieces {
				if closes(piece).is_some() {
					close(Arc::make_mut(piece));
					turn.asks = false;
				}
			}
		}
		let talk = self.data.bots.talks.get(&bot);
		if talk.is_some_and(|talk| talk.said.iter().any(|said| said.waits().is_some())) {
			self.change_talk(bot, |said| {
				for said in said.iter_mut().filter(|said| said.waits().is_some()) {
					change_pieces(said, &mut close);
				}
			});
		}
		let waits = self.inside(bot).brings.as_ref().and_then(|brings| {
			let (id, _) = brings.question.as_ref()?;
			Some(*id)
		});
		if waits.is_some_and(|id| closed.contains(&id)) {
			self.change_inside(bot, |inside| inside.brings = None);
			self.change_bot(bot, |bot| {
				if bot.state == BotState::Waiting {
					bot.state = BotState::Calm;
				}
			});
		}
	}

	/// What the bot that asked for this turn may do of it. What the person never let one do is not done
	/// by asking another, and a yes for one time was for what it did itself.
	pub(crate) fn asker_may(&self, bot: BotId, power: &Power, now: SystemTime) -> Option<Verdict> {
		let asker = self.inside(self.bots.asker(bot)?);
		Some(asker.may(None, power, now))
	}

	/// Whether it is not the thing of a bot, or of the one that it does it for.
	pub(crate) fn is_denied(&self, bot: BotId, power: &Power) -> bool {
		let asker = self.bots.asker(bot);
		(std::iter::once(bot).chain(asker)).any(|bot| is_never(&self.inside(bot).abilities, power))
	}

	/// Whether the person took something back since it was let do it.
	pub(crate) fn was_taken(&self, bot: BotId, power: &Power, since: SystemTime) -> bool {
		if let Power::Run { project } = *power {
			// What it runs in a project reads all of it.
			if self.was_taken(bot, &Power::Read { project }, since) {
				return true;
			}
		}
		let asker = self.bots.asker(bot);
		(std::iter::once(bot).chain(asker))
			.any(|bot| (self.inside(bot).taken_at(power)).is_some_and(|at| at >= since))
	}

	/// What the person let it do this for, when it is about to do it by itself and it was for something
	/// only.
	pub(crate) fn only_for(&self, bot: BotId, power: &Power, now: SystemTime) -> Option<String> {
		if self.bots.once(bot) == Some(power) || self.bot_could(bot, power, now) != Verdict::Yes {
			return None;
		}
		let asker = self.bots.asker(bot);
		let both: Vec<_> = (std::iter::once(bot).chain(asker))
			.map(|bot| self.inside(bot))
			.collect();
		let abilities = both.iter().flat_map(|inside| &inside.abilities);
		let given = abilities.filter(|known| {
			known.covers(power)
				&& matches!(known.leave, Leave::Given { .. })
				&& !known.only.is_empty()
		});
		let only: Vec<&str> = given.map(|known| &*known.only).collect();
		(!only.is_empty()).then(|| only.join("; "))
	}
}
