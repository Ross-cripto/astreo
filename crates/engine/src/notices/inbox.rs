//! What interrupts the person now: decided from what waits, and nothing else.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use super::{Channel, Notice, Notices, Quiet, TimeOfDay};
use crate::{
	Agent, BotId, Halt, Mark, QuestionId, Reaching, TaskId, agent::Trouble, clients::Viewer,
};

/// Who has something to tell the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
	Task(TaskId),
	Bot(BotId),
	/// The account of an agent.
	Account(Agent),
}

/// What there is to say of it. The words of `text`, `said` and `options` are of an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Say {
	Question {
		question: QuestionId,
		text: String,
		options: Vec<String>,
		#[serde(default)]
		reaching: Option<Reaching>,
		/// It asks for a yes to do something, so nobody should answer without reading all of it.
		permission: bool,
		/// More than one option can be chosen, which one button can't do.
		several: bool,
	},
	Plan {
		why: Option<crate::plan::Reason>,
	},
	Ready {
		/// How many files it changed, if any.
		files: usize,
		/// The last thing the agent said.
		said: Option<String>,
	},
	Stuck(Stuck),
	Bot {
		said: String,
	},
	/// Its week has got to one of its marks.
	Account {
		mark: Mark,
		/// In hundredths.
		used: f32,
		renews_at: Option<SystemTime>,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Stuck {
	Halt(Halt),
	Trouble(Trouble),
}

/// One notice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
	/// Tells it from every other, also from one before about the same.
	pub serial: u64,
	pub about: About,
	pub notice: Notice,
	pub say: Say,
	/// Since when it waits.
	pub since: SystemTime,
}

impl Alert {
	/// How long it stays on the screen while nobody points at it. What waits for an answer stays
	/// long enough to come back to the computer, and not so long that it is in the way all day:
	/// after it, the count on the icon and the list of tasks still say it.
	pub fn lasts(notice: Notice) -> Duration {
		Duration::from_secs(match notice {
			Notice::Question | Notice::Plan => 180,
			Notice::Stuck | Notice::Limit => 60,
			Notice::Ready | Notice::Bot => 30,
		})
	}
}

/// What the quiet hours held back, told once and together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Missed {
	pub serial: u64,
	pub about: Vec<About>,
}

impl Missed {
	pub const LASTS: Duration = Duration::from_secs(180);
}

/// What the window shows of all this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inbox {
	/// The oldest first.
	pub alerts: Vec<Arc<Alert>>,
	pub missed: Option<Missed>,
	/// How many wait for the person, told or not: the count on the icon.
	pub waiting: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeCommand {
	/// What the person has in front of their eyes now. Nothing is told about it.
	Looking(Vec<About>),
	/// The time has moved: quiet hours may have started or ended.
	Tick,
	/// Take a notice off the screen, by its serial. It is not told again.
	Dismiss(u64),
}

/// Why something waits. Another one is news; the same one is not told twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
	Question(QuestionId),
	Plan,
	Ready,
	Stuck,
	Quota,
	/// A bot, and when it said it.
	Bot(SystemTime),
	/// The week of an account got to a mark, and when that week ends.
	Mark(Mark, Option<SystemTime>),
}

impl Reason {
	pub fn notice(self) -> Notice {
		match self {
			Self::Question(_) => Notice::Question,
			Self::Plan => Notice::Plan,
			Self::Ready => Notice::Ready,
			Self::Stuck => Notice::Stuck,
			Self::Quota | Self::Mark(..) => Notice::Limit,
			Self::Bot(_) => Notice::Bot,
		}
	}
}

/// One task, bot or account there is now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fact {
	pub about: About,
	/// Why it waits, if it does.
	pub reason: Option<Reason>,
	/// It goes in the count of those that wait.
	pub counts: bool,
}

/// What is known when deciding.
pub(crate) struct Moment<'a> {
	/// Every task, bot and account there is, in the order of the sidebar.
	pub facts: &'a [Fact],
	pub notices: &'a Notices,
	pub quiet: &'a Quiet,
	pub at: TimeOfDay,
}

#[derive(Clone, Copy)]
struct Seen {
	reason: Option<Reason>,
	/// It already waited when it was first seen, so nothing of it is told until it stops waiting.
	old: bool,
}

/// What was already seen and told.
#[derive(Default)]
pub(crate) struct Ringer {
	seen: HashMap<About, Seen>,
	/// In each window.
	looking: HashMap<Viewer, Vec<About>>,
	/// What came up in quiet hours, in order.
	held: Vec<About>,
	/// What of it is in the disk.
	kept: Vec<About>,
	inbox: Inbox,
	/// The inbox as the window last heard it.
	told: Inbox,
	serials: u64,
}

impl Ringer {
	/// Goes on with what the quiet hours held back when Astreo closed.
	pub fn holding(held: Vec<About>) -> Self {
		Self {
			kept: held.clone(),
			held,
			..Self::default()
		}
	}

	/// What is held back, when it is not what is in the disk.
	pub fn to_keep(&mut self) -> Option<&[About]> {
		(self.kept != self.held).then(|| {
			self.kept.clone_from(&self.held);
			&*self.kept
		})
	}

	#[cfg(test)]
	pub fn inbox(&self) -> &Inbox {
		&self.inbox
	}

	/// The inbox, when it is not what was last told.
	pub fn news(&mut self) -> Option<Inbox> {
		(self.told != self.inbox).then(|| {
			self.told.clone_from(&self.inbox);
			self.inbox.clone()
		})
	}

	pub fn inbox_told(&self) -> &Inbox {
		&self.told
	}

	pub fn look_at(&mut self, viewer: Viewer, looking: Vec<About>) {
		self.looking.insert(viewer, looking);
	}

	pub fn leave(&mut self, viewer: Viewer) {
		self.looking.remove(&viewer);
	}

	pub fn dismiss(&mut self, serial: u64) {
		self.inbox.alerts.retain(|alert| alert.serial != serial);
		self.inbox.missed.take_if(|missed| missed.serial == serial);
	}

	/// Brings the notices up to what there is. `say` is asked only about what is told.
	pub fn hear(&mut self, now: &Moment, mut say: impl FnMut(About, Reason) -> (Say, SystemTime)) {
		let wants = |reason: Reason| now.notices.wants(reason.notice(), Channel::Computer);
		let quiet = now.quiet.covers(now.at);
		let mut reasons = HashMap::new();
		for fact in now.facts {
			reasons.insert(fact.about, fact.reason);
			let looked = self.looking.values().flatten().any(|it| *it == fact.about);
			// What is seen for the first time already was so, and is not news.
			let before = self.seen.get(&fact.about).copied().unwrap_or(Seen {
				reason: fact.reason,
				old: fact.reason.is_some(),
			});
			let changed = before.reason != fact.reason;
			// Nobody attends an account, so what it had got to does not hide what it gets to now.
			let is_mark = matches!(fact.reason, Some(Reason::Mark(..)));
			let old = before.old && fact.reason.is_some() && !(changed && is_mark);
			let seen = Seen {
				reason: fact.reason,
				old,
			};
			self.seen.insert(fact.about, seen);
			// The same that waited when Astreo closed may get a finer name once all of it is read.
			if changed && !old {
				self.forget(fact.about);
			}
			let new = fact.reason.filter(|_| changed && !old);
			if looked {
				self.forget(fact.about);
			} else if let Some(reason) = new.filter(|reason| wants(*reason)) {
				if quiet {
					self.held.push(fact.about);
				} else {
					self.tell(fact.about, reason, &mut say);
				}
			}
		}
		let gone: Vec<About> = (self.seen.keys())
			.filter(|about| !reasons.contains_key(about))
			.copied()
			.collect();
		for about in gone {
			self.seen.remove(&about);
			self.forget(about);
		}
		// What the person stopped wanting to be told about goes too.
		let stays = |about: &About| reasons.get(about).copied().flatten().is_some_and(wants);
		self.inbox.alerts.retain(|alert| stays(&alert.about));
		self.held.retain(stays);
		if let Some(missed) = &mut self.inbox.missed {
			missed.about.retain(stays);
		}
		self.inbox.missed.take_if(|missed| missed.about.is_empty());
		if !quiet && !self.held.is_empty() {
			let mut held = std::mem::take(&mut self.held);
			if let (1, None, Some(reason)) = (
				held.len(),
				&self.inbox.missed,
				reasons.get(&held[0]).copied().flatten(),
			) {
				self.tell(held[0], reason, &mut say);
			} else {
				if let Some(missed) = self.inbox.missed.take() {
					held.splice(0..0, missed.about);
				}
				self.serials += 1;
				self.inbox.missed = Some(Missed {
					serial: self.serials,
					about: held,
				});
			}
		}
		// What there is to say of one in sight may have arrived after it was told.
		for alert in &mut self.inbox.alerts {
			if let Some(reason) = reasons.get(&alert.about).copied().flatten() {
				let (said, _) = say(alert.about, reason);
				if alert.say != said || alert.notice != reason.notice() {
					let alert = Arc::make_mut(alert);
					alert.say = said;
					alert.notice = reason.notice();
				}
			}
		}
		self.inbox.waiting = now.facts.iter().filter(|fact| fact.counts).count();
	}

	fn tell(
		&mut self,
		about: About,
		reason: Reason,
		say: &mut impl FnMut(About, Reason) -> (Say, SystemTime),
	) {
		let (say, since) = say(about, reason);
		self.serials += 1;
		self.inbox.alerts.push(Arc::new(Alert {
			serial: self.serials,
			about,
			notice: reason.notice(),
			say,
			since,
		}));
	}

	/// It is attended, or it is not what it was.
	fn forget(&mut self, about: About) {
		self.inbox.alerts.retain(|alert| alert.about != about);
		self.held.retain(|held| *held != about);
		if let Some(missed) = &mut self.inbox.missed {
			missed.about.retain(|missed| *missed != about);
		}
		self.inbox.missed.take_if(|missed| missed.about.is_empty());
	}
}
