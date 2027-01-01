//! The days of a chart. Many of them are drawn by weeks, and a lot of them by months.

use astreo_engine::project::{AgentTokens, Datelike, Day, DayTotals};
use gpui::{App, SharedString};

use crate::text::project as text;

const MOST_DAYS: usize = 62;
const MOST_DAYS_BY_WEEK: usize = 371;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
	Day,
	Week,
	Month,
}

/// What one bar adds up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
	pub from: Day,
	pub tokens: Vec<AgentTokens>,
	pub added: u64,
	pub removed: u64,
}

pub fn groups(days: &[DayTotals]) -> (Unit, Vec<Group>) {
	let unit = if days.len() <= MOST_DAYS {
		Unit::Day
	} else if days.len() <= MOST_DAYS_BY_WEEK {
		Unit::Week
	} else {
		Unit::Month
	};
	let same = |one: &DayTotals, other: &DayTotals| match unit {
		Unit::Day => false,
		Unit::Week => one.day.iso_week() == other.day.iso_week(),
		Unit::Month => (one.day.year(), one.day.month()) == (other.day.year(), other.day.month()),
	};
	(unit, days.chunk_by(same).map(Group::of).collect())
}

impl Group {
	fn of(days: &[DayTotals]) -> Self {
		let mut tokens: Vec<AgentTokens> = Vec::new();
		for used in days.iter().flat_map(|day| &day.tokens) {
			match tokens.iter_mut().find(|known| known.agent == used.agent) {
				Some(known) => known.tokens += used.tokens,
				None => tokens.push(*used),
			}
		}
		// The same agent is always at the same place of a bar.
		tokens.sort_by_key(|used| used.agent as u8);
		Self {
			from: days[0].day,
			tokens,
			added: days.iter().map(|day| day.added).sum(),
			removed: days.iter().map(|day| day.removed).sum(),
		}
	}

	pub fn tokens(&self) -> u64 {
		self.tokens.iter().map(|used| used.tokens).sum()
	}

	/// Under the bar. Only some have it, so they never touch.
	pub fn tick(&self, unit: Unit, ix: usize, count: usize, cx: &App) -> Option<SharedString> {
		let every = match unit {
			Unit::Day if count <= 7 => 1,
			Unit::Day => 7 * count.div_ceil(35),
			Unit::Week | Unit::Month => count.div_ceil(6),
		};
		ix.is_multiple_of(every).then(|| match unit {
			Unit::Day | Unit::Week => text::short_day(self.from, cx).into(),
			Unit::Month => text::short_month(self.from, cx).into(),
		})
	}

	pub fn title(&self, unit: Unit, cx: &App) -> String {
		match unit {
			Unit::Day => text::day_title(self.from, cx),
			Unit::Week => text::week_of(&text::short_day(self.from, cx), cx),
			Unit::Month => text::full_month(self.from, cx),
		}
	}

	/// The title with nothing left out, for who hears it.
	pub fn said(&self, unit: Unit, cx: &App) -> String {
		match unit {
			Unit::Day => text::full_day(self.from, cx),
			_ => self.title(unit, cx),
		}
	}
}

#[cfg(test)]
mod tests {
	use astreo_engine::Agent;

	use super::*;

	fn days(count: usize) -> Vec<DayTotals> {
		let used = |agent, tokens| AgentTokens { agent, tokens };
		Day::from_ymd_opt(2026, 12, 2)
			.unwrap()
			.iter_days()
			.take(count)
			.map(|day| DayTotals {
				day,
				tokens: vec![used(Agent::Codex, 1), used(Agent::Claude, 2)],
				added: 3,
				removed: 1,
			})
			.collect()
	}

	#[test]
	fn nothing_is_lost_when_days_are_added_up() {
		for (count, unit, bars) in [
			(30, Unit::Day, 30),
			(100, Unit::Week, 15),
			(400, Unit::Month, 14),
		] {
			let (found, groups) = groups(&days(count));
			assert_eq!((found, groups.len()), (unit, bars));
			let tokens: u64 = groups.iter().map(Group::tokens).sum();
			let added: u64 = groups.iter().map(|group| group.added).sum();
			assert_eq!((tokens, added), (3 * count as u64, 3 * count as u64));
			assert_eq!(groups[0].tokens[0].agent, Agent::Claude);
		}
	}
}
