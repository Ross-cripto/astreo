//! What of the state waits for the person, and what to say of it.

use std::{borrow::Cow, sync::Arc, time::SystemTime};

use chrono::{Local, Timelike};

use super::{
	About, NoticeCommand, Say, Stuck, TimeOfDay,
	inbox::{Fact, Moment, Reason, Ringer},
};
use crate::{
	Agent, BotState, Cap, Conversation, Entry, Halt, Need, Task, TaskState, Update,
	agent::{AskKind, Now, Trouble, Window},
	conversation::said_last,
	engine::State,
};

impl State {
	pub(crate) fn notice_command(&mut self, command: NoticeCommand) {
		match command {
			NoticeCommand::Looking(about) => self.ringer.look_at(self.clients.asker(), about),
			// Every command is followed by a look at the notices, which reads the clock.
			NoticeCommand::Tick => {}
			NoticeCommand::Dismiss(serial) => self.ringer.dismiss(serial),
		}
	}

	/// Tells the window what interrupts now, when it is not what it was.
	pub(crate) fn tell_notices(&mut self) {
		let now = Local::now();
		let at = TimeOfDay::new(now.hour() as u8, now.minute() as u8).unwrap_or_default();
		let tasks = self.data.world.tasks().map(|task| {
			let reason = self.reason(task);
			Fact {
				about: About::Task(task.id),
				reason,
				counts: reason.is_some(),
			}
		});
		let bots = self.data.world.bots.iter().map(|bot| Fact {
			about: About::Bot(bot.id),
			reason: matches!(bot.state, BotState::Waiting | BotState::News)
				.then_some(Reason::Bot(bot.changed_at)),
			counts: bot.state == BotState::Waiting,
		});
		let accounts = Agent::ALL.into_iter().map(|agent| Fact {
			about: About::Account(agent),
			reason: (self.accounts.mark(agent, &self.settings.caps))
				.map(|(mark, week)| Reason::Mark(mark, week.renews_at)),
			counts: false,
		});
		let facts: Vec<Fact> = tasks.chain(bots).chain(accounts).collect();
		let mut ringer = std::mem::take(&mut self.ringer);
		let moment = Moment {
			facts: &facts,
			notices: &self.settings.notices,
			quiet: &self.settings.quiet,
			at,
		};
		ringer.hear(&moment, |about, reason| self.say_of(about, reason));
		self.ringer = ringer;
		self.keep_held();
		if let Some(inbox) = self.ringer.news() {
			self.tell(Update::Inbox(Arc::new(inbox)));
		}
	}

	/// As it was told, for somebody that has just come.
	pub(crate) fn tell_inbox(&self) {
		self.tell(Update::Inbox(Arc::new(self.ringer.inbox_told().clone())));
	}

	pub(crate) fn load_held(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		match store.held() {
			Ok(held) => self.ringer = Ringer::holding(held),
			Err(error) => self.tell(Update::Failed(error.into())),
		}
	}

	fn keep_held(&mut self) {
		if let Some(store) = &self.store
			&& let Some(held) = self.ringer.to_keep()
			&& let Err(error) = store.keep_held(held)
		{
			self.tell(Update::Failed(error.into()));
		}
	}

	fn reason(&self, task: &Task) -> Option<Reason> {
		let open = || {
			let conversation = self.data.conversations.get(&task.id)?;
			Some(Reason::Question(conversation.open_question()?.id))
		};
		match task.state {
			TaskState::Waiting(Need::Plan) => Some(Reason::Plan),
			TaskState::Waiting(Need::Answer | Need::Review { question: true }) => {
				Some(open().unwrap_or(Reason::Ready))
			}
			TaskState::Waiting(Need::Review { question: false }) => Some(Reason::Ready),
			// Paused by the person is not in anybody's way.
			TaskState::Paused => match self.stuck(task)? {
				// The notice of its account already says so.
				Stuck::Halt(Halt::Cap(Cap::Account { used_up: false, .. })) => None,
				Stuck::Trouble(Trouble::NoQuota { .. })
				| Stuck::Halt(Halt::Cap(Cap::Account { used_up: true, .. })) => Some(Reason::Quota),
				_ => Some(Reason::Stuck),
			},
			TaskState::Working { .. } | TaskState::Sent | TaskState::Done => None,
		}
	}

	fn stuck(&self, task: &Task) -> Option<Stuck> {
		let desk = &self.places.of.get(&task.id)?.desk();
		match (&desk.halt, &desk.now) {
			(Some(halt), _) => Some(Stuck::Halt(halt.clone())),
			(None, Now::Idle { trouble } | Now::Gone { trouble }) => {
				trouble.clone().map(Stuck::Trouble)
			}
			_ => None,
		}
	}

	fn say_of(&self, about: About, reason: Reason) -> (Say, SystemTime) {
		let id = match about {
			About::Task(id) => id,
			About::Bot(id) => {
				let bot = self.data.world.bot(id);
				let said = bot.map(|bot| bot.last.clone()).unwrap_or_default();
				let since = bot.map_or_else(SystemTime::now, |bot| bot.changed_at);
				return (Say::Bot { said }, since);
			}
			About::Account(agent) => {
				let mark = self.accounts.mark(agent, &self.settings.caps);
				let (mark, week) = mark.expect("only what has a reason is told");
				let Window {
					used,
					renews_at,
					seen_at,
				} = week;
				let say = Say::Account {
					mark,
					used,
					renews_at,
				};
				return (say, seen_at);
			}
		};
		let task = self.data.world.task(id);
		let since = task.map_or_else(SystemTime::now, |task| task.changed_at);
		let empty = Arc::<Conversation>::default();
		let conversation = self.data.conversations.get(&id).unwrap_or(&empty);
		let say = match reason {
			Reason::Question(question) => {
				let asked = conversation.open_question().filter(|it| it.id == question);
				let desk = self.places.of.get(&id).map(|place| place.desk());
				let ask = desk.and_then(|desk| desk.ask.as_ref());
				let ask = ask.filter(|ask| ask.question == question);
				Say::Question {
					question,
					text: asked.map(|it| it.text.clone()).unwrap_or_default(),
					options: asked.map(|it| it.options.clone()).unwrap_or_default(),
					reaching: asked.and_then(|it| it.reaching.clone()),
					permission: ask
						.is_some_and(|ask| matches!(ask.kind, AskKind::Permission { .. })),
					several: ask.is_some_and(|ask| ask.several),
				}
			}
			Reason::Plan => Say::Plan {
				why: self.data.reviews.get(&id).and_then(|review| {
					let plan = review.plan.as_ref()?;
					self.why_plan(id, plan).into_iter().next()
				}),
			},
			Reason::Ready | Reason::Bot(_) | Reason::Mark(..) => Say::Ready {
				files: conversation.ready.map_or(0, |ready| ready.files),
				said: said_last(
					conversation
						.entries
						.rsplit(|entry| matches!(**entry, Entry::Person { .. }))
						.next()
						.unwrap_or_default()
						.iter(),
				)
				.map(Cow::into_owned),
			},
			Reason::Stuck | Reason::Quota => Say::Stuck(
				task.and_then(|task| self.stuck(task))
					.unwrap_or(Stuck::Trouble(Trouble::Other {
						said: String::new(),
					})),
			),
		};
		(say, since)
	}
}
