//! When a bot does each of its tasks.

use chrono::{DateTime, Datelike, Days, LocalResult, NaiveTime, TimeDelta, TimeZone, Weekday};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Schedule {
	/// Only when the person asks.
	OnDemand,
	Every {
		minutes: u32,
	},
	Daily {
		at: Hour,
	},
	/// From Monday to Friday.
	Weekdays {
		at: Hour,
	},
	Weekly {
		day: Day,
		at: Hour,
	},
}

/// A time of the day where the person is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Hour {
	pub hour: u8,
	pub minute: u8,
}

impl Hour {
	pub const fn new(hour: u8, minute: u8) -> Self {
		Self { hour, minute }
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Day {
	Monday,
	Tuesday,
	Wednesday,
	Thursday,
	Friday,
	Saturday,
	Sunday,
}

impl Day {
	fn is(self, day: Weekday) -> bool {
		self as u32 == day.num_days_from_monday()
	}
}

impl Schedule {
	/// The first time after `after`. Nothing is ever due before or at it, so a task that was missed
	/// many times is due once.
	pub fn next<Z: TimeZone>(self, after: &DateTime<Z>) -> Option<DateTime<Z>> {
		let (at, wanted): (Hour, &dyn Fn(Weekday) -> bool) = match &self {
			Self::OnDemand => return None,
			Self::Every { minutes } => {
				return after
					.clone()
					.checked_add_signed(TimeDelta::minutes((*minutes).max(1).into()));
			}
			Self::Daily { at } => (*at, &|_| true),
			Self::Weekdays { at } => (*at, &|day| day.num_days_from_monday() < 5),
			Self::Weekly { day, at } => (*at, &|other| day.is(other)),
		};
		let time = NaiveTime::from_hms_opt(at.hour.into(), at.minute.into(), 0)?;
		// Eight days, because today's time may have passed for something that is once a week.
		(0..=7).find_map(|days| {
			let date = after.date_naive().checked_add_days(Days::new(days))?;
			if !wanted(date.weekday()) {
				return None;
			}
			let next = match after.timezone().from_local_datetime(&date.and_time(time)) {
				LocalResult::Single(next) | LocalResult::Ambiguous(next, _) => next,
				// The clocks jump over that time that night: it is done just after.
				LocalResult::None => after
					.timezone()
					.from_local_datetime(&(date.and_time(time) + TimeDelta::hours(1)))
					.earliest()?,
			};
			(next > *after).then_some(next)
		})
	}
}

#[cfg(test)]
mod tests {
	use chrono::{FixedOffset, NaiveDate, NaiveDateTime, Utc};

	use super::*;

	fn next(schedule: Schedule, after: &str) -> String {
		let after: DateTime<FixedOffset> = after.parse().unwrap();
		schedule
			.next(&after)
			.map_or_else(|| "never".into(), |next| next.to_rfc3339())
	}

	#[test]
	fn each_kind_has_its_next_time() {
		// A Thursday.
		let now = "2026-12-31T09:40:00+01:00";
		let at = Hour::new(3, 0);
		assert_eq!(next(Schedule::OnDemand, now), "never");
		assert_eq!(
			next(Schedule::Every { minutes: 10 }, now),
			"2026-12-31T09:50:00+01:00"
		);
		assert_eq!(
			next(Schedule::Daily { at }, now),
			"2027-01-01T03:00:00+01:00"
		);
		let at = Hour::new(17, 0);
		let friday = Schedule::Weekly {
			day: Day::Friday,
			at,
		};
		assert_eq!(next(friday, now), "2027-01-01T17:00:00+01:00");
		let thursday = Schedule::Weekly {
			day: Day::Thursday,
			at,
		};
		assert_eq!(next(thursday, now), "2026-12-31T17:00:00+01:00");
		assert_eq!(
			next(thursday, "2026-12-31T17:00:00+01:00"),
			"2027-01-07T17:00:00+01:00"
		);
		assert_eq!(
			next(Schedule::Weekdays { at }, "2027-01-01T17:00:00+01:00"),
			"2027-01-04T17:00:00+01:00"
		);
	}

	#[test]
	fn nothing_repeats_without_a_pause() {
		assert_eq!(
			next(Schedule::Every { minutes: 0 }, "2026-12-31T09:40:00+01:00"),
			"2026-12-31T09:41:00+01:00"
		);
	}

	/// A place where on 28 March 2027 the clocks go from 2:00 to 3:00.
	#[derive(Clone, Copy, Debug)]
	struct Jump;

	impl TimeZone for Jump {
		type Offset = FixedOffset;

		fn from_offset(_: &FixedOffset) -> Self {
			Self
		}

		fn offset_from_local_date(&self, _: &NaiveDate) -> LocalResult<FixedOffset> {
			unimplemented!("only times are asked for")
		}

		fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
			let jump = NaiveDate::from_ymd_opt(2027, 3, 28).unwrap();
			let hour = |hours| FixedOffset::east_opt(hours * 3600).unwrap();
			if *local < jump.and_hms_opt(2, 0, 0).unwrap() {
				LocalResult::Single(hour(1))
			} else if *local < jump.and_hms_opt(3, 0, 0).unwrap() {
				LocalResult::None
			} else {
				LocalResult::Single(hour(2))
			}
		}

		fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
			unimplemented!("only times are asked for")
		}

		fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
			let jump = NaiveDate::from_ymd_opt(2027, 3, 28).unwrap();
			let hours = if *utc < jump.and_hms_opt(1, 0, 0).unwrap() {
				1
			} else {
				2
			};
			FixedOffset::east_opt(hours * 3600).unwrap()
		}
	}

	#[test]
	fn a_time_the_clocks_jump_over_is_not_lost() {
		let now = "2027-03-27T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
		let schedule = Schedule::Daily {
			at: Hour::new(2, 30),
		};
		let next = schedule.next(&now.with_timezone(&Jump)).unwrap();
		assert_eq!(
			next.with_timezone(&Utc).to_rfc3339(),
			"2027-03-28T01:30:00+00:00"
		);
	}
}
