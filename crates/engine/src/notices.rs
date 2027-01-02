//! What may interrupt the person, and when.

mod facts;
mod inbox;
#[cfg(test)]
mod tests;

pub(crate) use inbox::Ringer;
pub use inbox::{About, Alert, Inbox, Missed, NoticeCommand, Say, Stuck};

use std::fmt;

use serde::{Deserialize, Serialize};

/// Something that waits for the person. Nothing else ever interrupts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Notice {
	/// An agent can't go on without an answer.
	Question,
	/// A plan is ready to be approved.
	Plan,
	/// A task is ready to be read.
	Ready,
	/// A task can't go on, and nobody asked anything.
	Stuck,
	/// A bot has something to say.
	Bot,
	/// The plan of an account is about to run out.
	Limit,
}

/// Where it is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
	Computer,
	Phone,
}

/// Which notices the person wants, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
	pub question: Channels,
	pub plan: Channels,
	pub ready: Channels,
	pub stuck: Channels,
	pub bot: Channels,
	pub limit: Channels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channels {
	pub computer: bool,
	pub phone: bool,
}

impl Default for Notices {
	fn default() -> Self {
		let both = Channels {
			computer: true,
			phone: true,
		};
		let computer = Channels {
			computer: true,
			phone: false,
		};
		Self {
			question: both,
			plan: both,
			ready: both,
			stuck: both,
			bot: computer,
			limit: computer,
		}
	}
}

impl Notices {
	pub fn wants(&self, notice: Notice, channel: Channel) -> bool {
		let channels = match notice {
			Notice::Question => self.question,
			Notice::Plan => self.plan,
			Notice::Ready => self.ready,
			Notice::Stuck => self.stuck,
			Notice::Bot => self.bot,
			Notice::Limit => self.limit,
		};
		match channel {
			Channel::Computer => channels.computer,
			Channel::Phone => channels.phone,
		}
	}

	pub fn set(&mut self, notice: Notice, channel: Channel, wanted: bool) {
		let channels = match notice {
			Notice::Question => &mut self.question,
			Notice::Plan => &mut self.plan,
			Notice::Ready => &mut self.ready,
			Notice::Stuck => &mut self.stuck,
			Notice::Bot => &mut self.bot,
			Notice::Limit => &mut self.limit,
		};
		match channel {
			Channel::Computer => channels.computer = wanted,
			Channel::Phone => channels.phone = wanted,
		}
	}

	/// Whether to tell it now: `at` is the time of the day where the person is.
	///
	/// What the hour holds back is not lost: [`Inbox`] tells it together once the quiet ends.
	pub fn interrupts(
		&self,
		quiet: &Quiet,
		notice: Notice,
		channel: Channel,
		at: TimeOfDay,
	) -> bool {
		self.wants(notice, channel) && !quiet.covers(at)
	}
}

/// The hours when nothing interrupts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quiet {
	pub on: bool,
	pub from: TimeOfDay,
	pub to: TimeOfDay,
}

impl Default for Quiet {
	fn default() -> Self {
		Self {
			on: true,
			from: TimeOfDay(22 * 60),
			to: TimeOfDay(8 * 60),
		}
	}
}

impl Quiet {
	/// The hour it starts is quiet and the one it ends is not. From an hour to the same one is none.
	pub fn covers(&self, at: TimeOfDay) -> bool {
		self.on
			&& if self.from <= self.to {
				(self.from..self.to).contains(&at)
			} else {
				at >= self.from || at < self.to
			}
	}
}

/// An hour and a minute of any day, as the person's clock says them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TimeOfDay(u16);

impl TimeOfDay {
	pub fn new(hour: u8, minute: u8) -> Option<Self> {
		(hour < 24 && minute < 60).then(|| Self(u16::from(hour) * 60 + u16::from(minute)))
	}

	/// Reads what somebody writes for an hour: `22:00`, `8`, `8.30` or `830`.
	pub fn read(text: &str) -> Option<Self> {
		let text = text.trim().trim_end_matches(['h', 'H']).trim_end();
		let (hour, minute) = match text.split_once([':', '.', ',', 'h', ' ']) {
			Some((hour, minute)) if minute.len() == 2 => (hour, minute),
			Some(_) => return None,
			None if matches!(text.len(), 3 | 4) && text.is_ascii() => text.split_at(text.len() - 2),
			None => (text, "0"),
		};
		let number = |text: &str| {
			let digits = (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
			digits.then(|| text.parse().ok()).flatten()
		};
		Self::new(number(hour)?, number(minute)?)
	}
}

impl fmt::Display for TimeOfDay {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		write!(f, "{}:{:02}", self.0 / 60, self.0 % 60)
	}
}

impl From<TimeOfDay> for String {
	fn from(time: TimeOfDay) -> Self {
		time.to_string()
	}
}

impl TryFrom<String> for TimeOfDay {
	type Error = &'static str;

	fn try_from(text: String) -> Result<Self, Self::Error> {
		Self::read(&text).ok_or("not a time of the day")
	}
}

#[cfg(test)]
mod hours {
	use super::*;

	fn at(text: &str) -> TimeOfDay {
		TimeOfDay::read(text).unwrap()
	}

	#[test]
	fn a_night_goes_over_midnight() {
		let night = Quiet::default();
		for quiet in ["22:00", "23:59", "0:00", "7:59"] {
			assert!(night.covers(at(quiet)), "{quiet}");
		}
		for loud in ["8:00", "12:00", "21:59"] {
			assert!(!night.covers(at(loud)), "{loud}");
		}
	}

	#[test]
	fn a_nap_stays_in_the_day() {
		let nap = Quiet {
			on: true,
			from: at("15:00"),
			to: at("16:30"),
		};
		assert!(nap.covers(at("15:00")) && nap.covers(at("16:29")));
		assert!(!nap.covers(at("16:30")) && !nap.covers(at("3:00")));
	}

	#[test]
	fn the_same_hour_twice_is_no_time_at_all() {
		let none = Quiet {
			on: true,
			from: at("9:00"),
			to: at("9:00"),
		};
		assert!(!none.covers(at("9:00")) && !none.covers(at("21:00")));
	}

	#[test]
	fn only_what_was_chosen_interrupts_and_never_at_night() {
		let (mut notices, mut quiet) = (Notices::default(), Quiet::default());
		let (day, night) = (at("12:00"), at("23:00"));
		let tells = |notices: &Notices, quiet: &Quiet, at| {
			notices.interrupts(quiet, Notice::Question, Channel::Computer, at)
		};
		assert!(tells(&notices, &quiet, day));
		assert!(!tells(&notices, &quiet, night));
		quiet.on = false;
		assert!(tells(&notices, &quiet, night));
		notices.set(Notice::Question, Channel::Computer, false);
		assert!(!tells(&notices, &quiet, day));
		assert!(notices.interrupts(&quiet, Notice::Question, Channel::Phone, day));
		assert!(!notices.interrupts(&quiet, Notice::Bot, Channel::Phone, day));
	}

	#[test]
	fn reads_an_hour_as_people_write_it() {
		for (text, said) in [
			("22:00", "22:00"),
			("8", "8:00"),
			(" 08:05 ", "8:05"),
			("8.30", "8:30"),
			("830", "8:30"),
			("2215", "22:15"),
			("9h", "9:00"),
			("0", "0:00"),
		] {
			assert_eq!(TimeOfDay::read(text).unwrap().to_string(), said, "{text}");
		}
		for text in [
			"", "24", "8:60", "8:3", "-1", "+1:00", "1:2:3", "noon", "12345", "ñ00",
		] {
			assert_eq!(TimeOfDay::read(text), None, "{text}");
		}
	}

	#[test]
	fn a_time_is_kept_as_it_is_read() {
		let quiet = Quiet::default();
		let kept = serde_json::to_string(&quiet).unwrap();
		assert_eq!(kept, r#"{"on":true,"from":"22:00","to":"8:00"}"#);
		assert_eq!(serde_json::from_str::<Quiet>(&kept).unwrap(), quiet);
		assert!(serde_json::from_str::<TimeOfDay>(r#""25:00""#).is_err());
	}
}
