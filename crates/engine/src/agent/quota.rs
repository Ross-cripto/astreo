//! How much of its plan an account has used, as its agent tells it over the protocol: `quota/status`
//! and `quota/status_update`. Nothing else is asked to anybody, and with no account but the agent's.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::trouble::seconds;

/// What an agent says of the plan of its account. What it does not say is not here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quota {
	/// The five hours that start with the first thing that is asked.
	pub hours: Option<Window>,
	pub week: Option<Window>,
}

/// A time with so much to spend, which starts again when it is over.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
	/// Of what it gives, in hundredths.
	pub used: f32,
	pub renews_at: Option<SystemTime>,
	/// When the agent said it.
	pub seen_at: SystemTime,
}

pub(crate) const HOURS: Duration = Duration::from_secs(5 * 3600);
pub(crate) const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

impl Quota {
	/// Only what the plan gives for everything: the rest is of one model, or money.
	pub(super) fn read(answer: &Value, now: SystemTime) -> Option<Self> {
		let pools = answer["pools"].as_array()?;
		let plan = pools
			.iter()
			.find(|pool| matches!(pool["poolId"].as_str(), Some("plan" | "codex")))?;
		let mut quota = Self::default();
		for meter in plan["meters"].as_array()? {
			let window = match meter["window"].as_str() {
				Some("PT5H") => &mut quota.hours,
				Some("P7D" | "P1W") => &mut quota.week,
				_ => continue,
			};
			let used = match meter["usedPercent"].as_f64() {
				Some(used) => used.clamp(0., 100.) as f32,
				None if meter["status"] == "exceeded" => 100.,
				None => continue,
			};
			*window = Some(Window {
				used,
				renews_at: meter["resetsAt"].as_str().and_then(date),
				seen_at: now,
			});
		}
		(quota != Self::default()).then_some(quota)
	}

	/// The last that is said is what counts, also when it is less: plans change and weeks are given.
	/// What is not said stays as it was.
	pub(crate) fn hear(&mut self, said: Self) {
		self.hours = said.hours.or(self.hours);
		self.week = said.week.or(self.week);
	}
}

impl Quota {
	/// Only what is new in it since this same session said `before`: another one of the account can
	/// know better what was said then.
	pub(crate) fn since(mut self, before: Self) -> Self {
		self.hours.take_if(|hours| before.hours == Some(*hours));
		self.week.take_if(|week| before.week == Some(*week));
		self
	}
}

fn date(text: &str) -> Option<SystemTime> {
	let seconds = u64::try_from(seconds(text)?).ok()?;
	Some(UNIX_EPOCH + Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;

	fn at(seconds: u64) -> SystemTime {
		UNIX_EPOCH + Duration::from_secs(seconds)
	}

	#[test]
	fn reads_the_plan_and_neither_money_nor_what_is_of_one_model() {
		let now = at(1_798_700_000);
		let claude = json!({ "pools": [
			{ "poolId": "seven_day_opus", "meters": [
				{ "meterId": "seven_day_opus", "usedPercent": 90, "window": "P7D" },
			] },
			{ "poolId": "plan", "label": "Max", "state": "available", "meters": [
				{ "meterId": "five_hour", "usedPercent": 42.3, "window": "PT5H", "resetsAt": "2027-01-01T10:00:00Z" },
				{ "meterId": "seven_day", "usedPercent": 61, "window": "P7D" },
			] },
			{ "poolId": "extra_usage", "meters": [
				{ "meterId": "extra_usage", "used": 12.5, "limit": 50, "unit": "USD", "window": "P1M" },
			] },
		] });
		let quota = Quota::read(&claude, now).unwrap();
		let window = |used, renews_at| {
			Some(Window {
				used,
				renews_at,
				seen_at: now,
			})
		};
		assert_eq!(quota.hours, window(42.3, Some(at(1_798_797_600))));
		assert_eq!(quota.week, window(61., None));

		let codex = json!({ "pools": [
			{ "poolId": "codex", "state": "exhausted", "meters": [
				{ "meterId": "primary", "usedPercent": 104, "window": "PT5H", "status": "exceeded" },
				{ "meterId": "secondary", "usedPercent": 12, "window": "P30D" },
			] },
			{ "poolId": "credits", "meters": [{ "meterId": "balance", "remaining": 3 }] },
		] });
		let quota = Quota::read(&codex, now).unwrap();
		assert_eq!((quota.hours, quota.week), (window(100., None), None));
	}

	#[test]
	fn who_says_nothing_has_nothing() {
		for answer in [
			json!({}),
			json!({ "pools": [] }),
			json!({ "pools": [{ "poolId": "plan", "meters": [] }] }),
			json!({ "pools": [{ "poolId": "credits", "meters": [{ "remaining": 3 }] }] }),
		] {
			assert_eq!(Quota::read(&answer, UNIX_EPOCH), None);
		}
	}
}
