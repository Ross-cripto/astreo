//! What is heard from a bot while its turn goes on.

use std::{sync::Arc, time::SystemTime};

use super::{
	Asked, Brings, Choices, Control, Did, Friend, Heard, Owner, Piece, Ran, Request, Snag, Source,
	Steps, What, Why,
	about::About,
	is_never,
	state::{With, change_pieces},
	words::one_line,
};
use crate::{Agent, BotId, QuestionId, engine::State};

impl State {
	/// Something a bot says, in the turn that has that number.
	pub(super) fn hear_bot(&mut self, bot: BotId, number: u64, heard: Heard, now: SystemTime) {
		if !self.bots.is_turn(bot, number) {
			return;
		}
		match heard {
			Heard::Text(text) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				if let Some(Piece::Text(said)) = turn.pieces.last_mut().map(Arc::make_mut) {
					said.push_str(&text);
				} else {
					// A gap is only needed between words.
					let text = text.trim_start();
					if text.is_empty() {
						return;
					}
					turn.pieces.push(Arc::new(Piece::Text(text.into())));
				}
				self.write_turn(bot, now);
			}
			Heard::Doing(doing) => self.change_bot(bot, |bot| bot.last = one_line(&doing)),
			Heard::Did {
				text,
				seconds,
				command,
				good,
			} => {
				if let Some(line) = command.clone() {
					self.change_inside(bot, |inside| {
						inside.commands.push(Ran {
							line,
							good,
							at: now,
						});
						let extra = inside.commands.len().saturating_sub(Ran::MOST);
						inside.commands.drain(..extra);
					});
				}
				let did = Did {
					text,
					seconds,
					command,
					good,
				};
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				match turn.pieces.last_mut().map(Arc::make_mut) {
					Some(Piece::Steps(steps) | Piece::Browser(steps)) => steps.did.push(did),
					_ => turn
						.pieces
						.push(Arc::new(Piece::Steps(Steps { did: vec![did] }))),
				}
				self.write_turn(bot, now);
			}
			Heard::Show(piece) => {
				if matches!(
					piece,
					Piece::Finding(_) | Piece::Rows(_) | Piece::Chart(_) | Piece::Pictures { .. }
				) {
					self.add_piece(bot, piece, now);
				}
			}
			Heard::Question {
				options,
				power,
				job,
				bot: new,
				agent,
			} => {
				let id = self.next_question(bot);
				let question = Piece::Question(Choices {
					id,
					options,
					power,
					job,
					bot: new.filter(|_| self.inside(bot).helper),
					agent: agent.filter(|_| self.inside(bot).helper),
					answer: None,
				});
				self.ask_person(bot, question, now);
			}
			Heard::Wants {
				title,
				only,
				power,
				also,
				per_day,
				options,
			} => {
				let inside = self.inside(bot);
				let mut powers = std::iter::once(power)
					.chain(also)
					.filter(|power| power.can_be_wanted() && !is_never(&inside.abilities, power));
				let Some(power) = powers.next() else {
					return;
				};
				let also = powers.collect();
				let id = self.next_question(bot);
				let request = Piece::Wants(Request {
					id,
					title,
					only,
					power,
					also,
					per_day,
					options,
					given: None,
				});
				self.ask_person(bot, request, now);
			}
			Heard::Brings { title, detail, see } => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.brings = Some(Brings {
					title,
					detail,
					see,
					question: None,
					tasks: Vec::new(),
					at: now,
				});
			}
			Heard::About(tasks, see) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.about = About { tasks, see };
			}
			Heard::Measured(measure) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.with.measured = Some(measure);
			}
			Heard::WentBad => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.with.bad = true;
			}
			Heard::Remember {
				text,
				of_person,
				line,
			} => {
				let owner = match of_person {
					true => Owner::Person,
					false => Owner::Bot(bot),
				};
				let memory = Arc::make_mut(&mut self.data.bots.memory);
				let line = line.filter(|line| memory.of(owner).any(|known| known.id == *line));
				let kept = memory.learn(owner, line, &text, Source::Bot(bot), now);
				if let Ok(kept) = kept {
					self.tell_memory();
					if let super::Learnt::Kept(_) = kept {
						self.add_piece(bot, Piece::Remembers(one_line(&text)), now);
					}
				}
			}
			Heard::Because(why) => {
				let why = Arc::new(Piece::Because(one_line(&why)));
				// Once is enough for all that it does for the same.
				if !self.bots.turns[&bot].pieces.contains(&why) {
					self.add_piece(bot, Piece::clone(&why), now);
				}
			}
			Heard::NewJob(job) => {
				let name = job.name.clone();
				if self.add_job(bot, job, now) {
					self.add_piece(bot, Piece::NewJob(name), now);
				}
			}
			Heard::AboutMe {
				name,
				purpose,
				sentence,
				never,
			} => {
				// Once it is made, only the person changes what it is.
				if self.inside(bot).making {
					self.change_inside(bot, |inside| {
						inside.introduced = true;
						inside.leave_out(never, now);
					});
					self.change_bot_itself(bot, Some(name), Some(sentence), None);
					self.change_bot(bot, |bot| bot.purpose = one_line(&purpose));
				}
			}
			Heard::AskBot {
				bot: other,
				about,
				text,
			} => self.ask_other_bot(bot, other, about, text, now),
			Heard::Browser(browser) => {
				let inside = self.inside(bot);
				let known = (inside.browser.as_ref())
					.is_some_and(|known| Arc::ptr_eq(&known.page, &browser.page));
				if !known {
					self.change_inside(bot, |inside| inside.browser = Some(browser));
				}
				let mut pieces = self.bots.turns[&bot].pieces.iter();
				if !pieces.any(|piece| matches!(&**piece, Piece::Browser(_))) {
					self.add_piece(bot, Piece::Browser(Steps::default()), now);
				}
			}
			Heard::NeedsBrowser => {
				self.change_browser(bot, |browser| browser.awaited = true);
				// They may have given it back before this was heard.
				self.go_on_with_browser(bot);
			}
			Heard::GivesBrowser => {
				if self.inside(bot).browser.is_some() {
					self.give_browser(bot, Control::Person);
					self.change_browser(bot, |browser| browser.awaited = true);
					let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
					turn.asks = true;
				}
				self.end_turn(bot, now);
			}
			Heard::Model { agent, name } => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.agent = Some(agent);
				self.name_model(bot, agent, name);
			}
			Heard::Done => {
				let turn = &self.bots.turns[&bot];
				if turn.is_talk() && turn.pieces.is_empty() {
					// The person would wait for an answer that does not come.
					self.fail_turn(bot, Snag::Other, String::new(), now);
				} else {
					self.end_turn(bot, now);
				}
			}
			Heard::Failed(detail) => self.fail_turn(bot, Snag::Other, detail, now),
			Heard::Stuck { why, detail } => self.fail_turn(bot, why, detail, now),
		}
	}

	pub(super) fn name_model(&mut self, bot: BotId, agent: Agent, name: String) {
		let agent = Some(agent);
		let inside = self.inside(bot);
		let model = match name.is_empty() {
			true => inside.model.clone().filter(|_| inside.agent == agent),
			false => Some(name),
		};
		if (inside.agent, &inside.model) != (agent, &model) {
			self.change_inside(bot, |inside| (inside.agent, inside.model) = (agent, model));
		}
	}

	fn next_question(&mut self, bot: BotId) -> QuestionId {
		let mut id = 0;
		self.change_inside(bot, |inside| {
			inside.last += 1;
			id = inside.last;
		});
		QuestionId(id)
	}

	fn ask_person(&mut self, bot: BotId, piece: Piece, now: SystemTime) {
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			turn.asks = true;
		}
		self.add_piece(bot, piece, now);
		self.end_turn(bot, now);
	}

	fn ask_other_bot(
		&mut self,
		bot: BotId,
		other: BotId,
		about: String,
		text: String,
		now: SystemTime,
	) {
		let may = self.bots.asks_others(bot) && bot != other && !self.inside(other).paused;
		if !may || self.data.world.bot(other).is_none() {
			return;
		}
		let asked = Piece::Asked(Asked {
			bot: other,
			said: vec![(bot, one_line(&text))],
		});
		self.add_piece(bot, asked, now);
		for (bot, friend) in [(bot, other), (other, bot)] {
			self.change_inside(bot, |inside| {
				inside.friends.retain(|known| known.bot != friend);
				inside.friends.insert(
					0,
					Friend {
						bot: friend,
						about: about.clone(),
						at: now,
					},
				);
			});
		}
		// What it has said so far stays, and it goes on when the other answers.
		if let Some(job) = self.bots.turns[&bot].with.job {
			self.cut_to_view(bot, job);
			self.put_turn(bot, now);
		}
		let turn = self.bots.turns.remove(&bot).expect("it is this turn");
		self.change_bot(bot, |bot| bot.state = turn.before.0);
		let goes_on = With {
			job: turn.with.job,
			acted: turn.has_acted(),
			measured: turn.with.measured,
			bad: turn.with.bad,
			asked: turn.with.asked + 1,
			..With::default()
		};
		let with = With {
			goes_on: Some(Box::new(goes_on)),
			..With::default()
		};
		self.give_turn_with(other, Why::Bot(bot), text.into(), with);
	}

	pub(super) fn add_answer(&mut self, asker: BotId, other: BotId, answer: &str) {
		self.change_talk(asker, |said| {
			let asked = said.iter_mut().rev().find(|said| {
				matches!(&said.what, What::Bot { pieces } if pieces
					.iter()
					.any(|piece| matches!(&**piece, Piece::Asked(asked) if asked.bot == other)))
			});
			if let Some(said) = asked {
				change_pieces(said, |piece| {
					if let Piece::Asked(asked) = piece
						&& asked.bot == other
						&& asked.said.len() == 1
						&& !answer.is_empty()
					{
						asked.said.push((other, answer.to_owned()));
					}
				});
			}
		});
	}
}
