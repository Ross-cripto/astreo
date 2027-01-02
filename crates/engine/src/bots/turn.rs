//! A turn of a bot: when it begins, how it is written and how it is left at its end.

use std::{collections::VecDeque, sync::Arc, time::SystemTime};

use super::{
	Brings, Line, Owner, Piece, Said, Snag, Turn, Voice, What, Why,
	about::About,
	projects_of,
	state::{Later, Now, With},
	words::{first_sentence, last_question, options},
};
use crate::{Agent, BotId, BotState, ProjectId, Written, engine::State};

impl State {
	pub(super) fn change_queued(&mut self, bot: BotId) {
		let queued = !self.bots.turns.contains_key(&bot)
			&& (self.bots.later.get(&bot)).is_some_and(|later| !later.is_empty());
		if self.inside(bot).queued != queued {
			self.change_inside(bot, |inside| inside.queued = queued);
		}
	}

	/// Goes on with what waited for a bot to end. The person goes before what is done by itself.
	pub(crate) fn start_queued(&mut self) {
		while self.bots.mind.is_some() {
			let in_harness = self.bots.in_harness.values();
			let busy = self.bots.turns.len() + in_harness.filter(|it| it.is_busy()).count();
			if busy >= usize::from(self.settings.caps.bots_at_once.max(1)) {
				return;
			}
			if self.start_in_harness() {
				continue;
			}
			let next = (self.bots.later.iter())
				.filter(|(bot, _)| !self.bots.turns.contains_key(bot))
				.filter_map(|(bot, later)| Some((*bot, later.front()?)))
				.min_by_key(|(_, later)| (matches!(later.why, Why::Job(_)), later.number))
				.map(|(bot, _)| bot);
			let Some(bot) = next else {
				return;
			};
			let later = self.bots.later.get_mut(&bot).and_then(VecDeque::pop_front);
			if let Some(later) = later {
				self.start_turn(bot, later);
			}
			self.change_queued(bot);
		}
	}

	/// Tells a bot to do something, now or when it ends what it is doing. Without a mind nobody
	/// answers.
	pub(super) fn give_turn(&mut self, bot: BotId, why: Why, text: Written) {
		self.give_turn_with(bot, why, text, With::default());
	}

	pub(super) fn give_turn_with(&mut self, bot: BotId, why: Why, text: Written, with: With) {
		if self.bots.mind.is_none() || self.data.world.bot(bot).is_none() {
			return;
		}
		if self.inside(bot).paused && !matches!(why, Why::Person | Why::Browser) {
			return;
		}
		let later = self.bots.later_of(why, text, with);
		self.bots.later.entry(bot).or_default().push_back(later);
		self.start_queued();
		self.change_queued(bot);
	}

	/// Takes out what a bot had to do, but for what is kept.
	pub(super) fn leave_later(&mut self, bot: BotId, keeps: impl Fn(&Why) -> bool) {
		let later = self.bots.later.remove(&bot).unwrap_or_default();
		let (keep, left): (VecDeque<_>, VecDeque<_>) =
			(later.into_iter()).partition(|later| keeps(&later.why));
		self.bots.later.insert(bot, keep);
		for left in left {
			self.go_on_without(bot, left.why, left.with);
		}
	}

	/// Nobody is left waiting for the answer of a bot that is not going to give it.
	pub(super) fn go_on_without(&mut self, bot: BotId, why: Why, with: With) {
		if let Why::Bot(asker) = why {
			let with = with.goes_on.map(|with| *with).unwrap_or_default();
			self.give_turn_with(asker, Why::Answer(bot), "".into(), with);
		}
	}

	/// What a bot is told to do, with all it has to know about itself. There is none for a bot that
	/// is gone.
	pub(super) fn turn(
		&mut self,
		bot: BotId,
		why: Why,
		text: Written,
		with: &With,
		harness: Option<ProjectId>,
	) -> Option<Turn> {
		let row = self.data.world.bot(bot).cloned()?;
		let inside = self.inside(bot);
		let abilities = self.abilities(bot);
		let projects = projects_of(&abilities, &self.data.world);
		let memory = self.bot_memory(bot, &projects);
		let beside = inside.beside(&self.data.world);
		let source = self.source_for_bot(beside, &text);
		Some(Turn {
			bot,
			name: row.name.clone(),
			purpose: inside.purpose.clone(),
			why,
			job: with.job,
			text,
			chosen: with.chosen,
			source,
			harness,
			abilities,
			memory,
			projects: projects
				.iter()
				.filter_map(|project| self.data.world.project(*project).cloned())
				.collect(),
		})
	}

	/// What a bot with these projects has to remember.
	pub(crate) fn bot_memory(&self, bot: BotId, projects: &[ProjectId]) -> Vec<Arc<Line>> {
		let owners = [Owner::Person, Owner::Bot(bot)]
			.into_iter()
			.chain(projects.iter().map(|project| Owner::Project(*project)));
		owners
			.flat_map(|owner| self.data.bots.memory.of(owner))
			.cloned()
			.collect()
	}

	fn start_turn(&mut self, bot: BotId, later: Later) {
		if matches!(later.why, Why::Person | Why::Browser) {
			self.wake_bot(bot, SystemTime::now());
		}
		let Some(mind) = self.bots.mind() else {
			return;
		};
		let (why, text) = (later.why.clone(), later.text.clone());
		let Some(turn) = self.turn(bot, why, text, &later.with, None) else {
			return;
		};
		let number = later.number;
		self.bots.forget_failed(bot, &later);
		self.set_turn(bot, later);
		self.change_bot(bot, |bot| {
			bot.state = BotState::Working;
			bot.last = String::new();
			bot.changed_at = SystemTime::now();
		});
		mind.think(
			turn,
			Voice {
				bot,
				harness: None,
				turn: number,
				back: self.back(),
			},
		);
	}

	pub(super) fn set_turn(&mut self, bot: BotId, later: Later) {
		let Some(row) = self.data.world.bot(bot).cloned() else {
			return;
		};
		let Later {
			number,
			why,
			text,
			with,
		} = later;
		let (place, pieces) = self.goes_on_at(bot, &why).unzip();
		self.bots.turns.insert(
			bot,
			Now {
				number,
				why,
				text,
				with,
				agent: None,
				before: (row.state, row.last.clone()),
				pieces: pieces.unwrap_or_default(),
				place,
				brings: None,
				about: About::default(),
				asks: false,
			},
		);
	}

	pub(super) fn retry_bot(&mut self, bot: BotId) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot).cloned().unwrap_or_default();
		let at = talk.stopped_at();
		let failed = match self.bots.failed.remove(&bot) {
			Some((failed, _)) => failed,
			None if at.is_none_or(|at| at + 1 == talk.said.len()) => {
				self.last_asked(bot).into_iter().collect()
			}
			// It was done by itself since then.
			None => Vec::new(),
		};
		// What went wrong is over, and what it had said before stays.
		if let Some(at) = at {
			self.change_talk(bot, |said| {
				if let What::Bot { pieces } = &mut Arc::make_mut(&mut said[at]).what {
					pieces.retain(|piece| !matches!(&**piece, Piece::Trouble { .. }));
				}
			});
		}
		for Later {
			why, text, with, ..
		} in failed
		{
			self.give_turn_with(bot, why, text, with);
		}
	}

	/// The last that the person said to a bot, to do it again.
	pub(super) fn last_asked(&mut self, bot: BotId) -> Option<Later> {
		self.load_talk(bot);
		let mut said = self.data.bots.talks.get(&bot)?.said.iter().rev();
		let (text, chosen) = said.find_map(|said| match &said.what {
			What::Person { text, chosen } => Some((text.clone(), *chosen)),
			What::Bot { .. } => None,
		})?;
		Some(self.bots.later_of(Why::Person, text, With::chosen(chosen)))
	}

	/// Goes on with the bots that were waiting for the person to sign in.
	pub(crate) fn retry_signed_out_bots(&mut self, agent: Agent) {
		self.retry_failed(|why| *why == Snag::SignedOut { agent });
	}

	/// Goes on with what could not be done for one of these reasons, also of a harness. What had already
	/// opened or made something waits for the person, who sees it.
	pub(super) fn retry_failed(&mut self, is_over: impl Fn(&Snag) -> bool) {
		let failed = self.bots.failed.iter();
		let bots = failed.filter(|(bot, (failed, why))| {
			is_over(why)
				&& !self.inside(**bot).paused
				&& !failed.iter().any(|failed| failed.with.acted)
		});
		for bot in bots.map(|(bot, _)| *bot).collect::<Vec<_>>() {
			self.retry_bot(bot);
		}
		self.retry_failed_harnesses(is_over);
	}

	pub(super) fn fail_turn(&mut self, bot: BotId, why: Snag, detail: String, now: SystemTime) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot);
		let last = talk.and_then(|talk| talk.said.last()?.trouble());
		// A task that is done every hour would say every hour that nobody is signed in.
		let known = why != Snag::Other && last == Some(&why);
		let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
		turn.with.bad = true;
		let failed = Later {
			number: turn.number,
			why: turn.why.clone(),
			text: turn.text.clone(),
			with: With {
				bad: false,
				acted: turn.has_acted(),
				..turn.with.clone()
			},
		};
		let is_known = known && (turn.with.job.is_some() || why == Snag::Cut);
		// Who asked for it goes on without it, and would not expect an answer later.
		if !matches!(turn.why, Why::Bot(_)) {
			self.bots.keep_failed(bot, failed, why.clone());
		}
		if !is_known {
			self.add_piece(bot, Piece::Trouble { why, detail }, now);
		}
		self.end_turn(bot, now);
	}

	pub(crate) fn add_piece(&mut self, bot: BotId, piece: Piece, now: SystemTime) {
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			turn.pieces.push(Arc::new(piece));
			self.write_turn(bot, now);
		}
	}

	/// Shows what a bot has said so far, when the person is who it talks to. What comes of a task is
	/// shown whole at its end, and what it tells another bot is in the conversation of that one.
	pub(super) fn write_turn(&mut self, bot: BotId, now: SystemTime) {
		if self.bots.turns.get(&bot).is_some_and(Now::is_talk) {
			self.put_turn(bot, now);
		}
	}

	pub(super) fn put_turn(&mut self, bot: BotId, now: SystemTime) {
		if !self.load_talk(bot) {
			return;
		}
		let Some(turn) = self.bots.turns.get_mut(&bot) else {
			return;
		};
		let pieces = turn.pieces.clone();
		let said = &mut Arc::make_mut(self.data.bots.talks.entry(bot).or_default()).said;
		match turn.place.and_then(|place| said.get_mut(place)) {
			Some(said) => Arc::make_mut(said).what = What::Bot { pieces },
			None => {
				turn.place = Some(said.len());
				said.push(Arc::new(Said {
					at: now,
					what: What::Bot { pieces },
				}));
			}
		}
		self.tell_talk(bot);
	}

	pub(super) fn end_turn(&mut self, bot: BotId, now: SystemTime) {
		let Some(turn) = self.bots.turns.get(&bot) else {
			return;
		};
		match turn.why.clone() {
			Why::Bot(asker) => {
				let turn = self.bots.turns.remove(&bot).expect("it is there");
				let acted = turn.has_acted();
				// What it did for another is its own doing, and the person sees it where it speaks.
				let did = turn.pieces.iter();
				let did = did.filter(|it| matches!(***it, Piece::Task(_) | Piece::Because(_)));
				let pieces: Vec<_> = did.cloned().collect();
				if !pieces.is_empty() {
					self.change_talk(bot, |said| {
						said.push(Arc::new(Said {
							at: now,
							what: What::Bot { pieces },
						}));
					});
				}
				let answer = Said {
					at: now,
					what: What::Bot {
						pieces: turn.pieces,
					},
				}
				.words();
				let (state, last) = turn.before;
				self.change_bot(bot, |bot| {
					bot.state = state;
					bot.last = last;
				});
				self.add_answer(asker, bot, &answer);
				let mut with = turn.with.goes_on.map(|with| *with).unwrap_or_default();
				with.acted |= acted;
				self.give_turn_with(asker, Why::Answer(bot), answer.into(), with);
			}
			_ => match turn.with.job {
				Some(job) => {
					let news = self.end_job(bot, job, now);
					if !self.bots.turns[&bot].pieces.is_empty() {
						self.put_turn(bot, now);
					}
					self.settle(bot, news, now);
				}
				None => self.settle(bot, true, now),
			},
		}
		self.keep_paused();
		self.start_queued();
	}

	/// Leaves a bot as it is after saying something.
	fn settle(&mut self, bot: BotId, news: bool, now: SystemTime) {
		let turn = self.bots.turns.remove(&bot).expect("it is this turn");
		if turn.pieces.is_empty() {
			let (state, last) = turn.before;
			self.change_bot(bot, |bot| {
				bot.state = state;
				bot.last = last;
			});
			return;
		}
		let said = Said {
			at: now,
			what: What::Bot {
				pieces: turn.pieces,
			},
		};
		let words = said.words();
		let asks = turn.asks.then(|| said.waits()).flatten();
		let mut last = match asks {
			Some(_) => last_question(&words),
			None => first_sentence(&words),
		};
		// Why it could not go on has no words, and neither has what it only shows.
		if last.is_empty() {
			let inside = self.inside(bot);
			let job = (inside.jobs.iter()).find(|job| Some(job.id) == turn.with.job);
			last = job.map_or(turn.before.1, |job| job.name.clone());
		}
		let open = self.bots.open.values().any(|open| *open == bot);
		if turn.asks || news && !open {
			let question = asks.map(|id| (id, options(&said)));
			let brings = turn.brings.unwrap_or_else(|| Brings {
				title: last.clone(),
				detail: String::new(),
				question: None,
				see: None,
				tasks: Vec::new(),
				at: now,
			});
			let brings = Brings { question, ..brings };
			let brings = match &said.what {
				What::Bot { pieces } => self.with_about(brings, turn.about, pieces),
				_ => brings,
			};
			self.change_inside(bot, |inside| inside.brings = Some(brings));
		}
		self.change_bot(bot, |bot| {
			bot.last = last;
			bot.changed_at = now;
			bot.state = if turn.asks {
				BotState::Waiting
			} else if news && !open {
				BotState::News
			} else {
				BotState::Calm
			};
		});
	}
}
