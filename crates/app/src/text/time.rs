//! The days, the hours and when something was, as the person reads them.

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Datelike, Local, Timelike};
use gpui::App;

use super::{Language, language, texts};

texts! {
	now = "now" / "ahora";
	minutes(count: u64) = "{count} min" / "{count} min";
	yesterday = "yesterday" / "ayer";
	days(count: i32) = "{count} days" / "{count} días";
	hours_and_minutes(hours: u64, minutes: u64) = "{hours} h {minutes} min" / "{hours} h {minutes} min";
	hours(count: u64) = "{count} h" / "{count} h";
	just_now = "just now" / "ahora mismo";
	time_ago(time: &str) = "{time} ago" / "hace {time}";
	at_time(time: &str) = "at {time}" / "a las {time}";
	on_day(day: &str) = "on {day}" / "el {day}";
}

/// Monday first.
const DAYS: [[&str; 7]; 2] = [
	[
		"Monday",
		"Tuesday",
		"Wednesday",
		"Thursday",
		"Friday",
		"Saturday",
		"Sunday",
	],
	[
		"lunes",
		"martes",
		"miércoles",
		"jueves",
		"viernes",
		"sábado",
		"domingo",
	],
];
const MONTHS: [[&str; 12]; 2] = [
	[
		"January",
		"February",
		"March",
		"April",
		"May",
		"June",
		"July",
		"August",
		"September",
		"October",
		"November",
		"December",
	],
	[
		"enero",
		"febrero",
		"marzo",
		"abril",
		"mayo",
		"junio",
		"julio",
		"agosto",
		"septiembre",
		"octubre",
		"noviembre",
		"diciembre",
	],
];

/// The moment in the time zone of this computer. Nothing for one no calendar holds, as a file may
/// claim.
pub fn local(time: SystemTime) -> Option<DateTime<Local>> {
	let seconds = match time.duration_since(UNIX_EPOCH) {
		Ok(after) => i64::try_from(after.as_secs()).ok()?,
		Err(before) => -i64::try_from(before.duration().as_secs()).ok()?,
	};
	DateTime::from_timestamp(seconds, 0).map(|time| time.with_timezone(&Local))
}

/// How many days from the one of `from` to the one of `to`.
pub fn days_between(from: SystemTime, to: SystemTime) -> i32 {
	let (Some(from), Some(to)) = (local(from), local(to)) else {
		return 0;
	};
	let days = (to.date_naive() - from.date_naive()).num_days();
	i32::try_from(days).unwrap_or_default()
}

/// «lunes», for the day that comes `from_monday` days after it.
pub fn weekday_name(from_monday: usize, cx: &App) -> &'static str {
	DAYS[usize::from(language(cx) == Language::Spanish)][from_monday % 7]
}

pub fn weekday(day: &impl Datelike, cx: &App) -> &'static str {
	weekday_name(day.weekday().num_days_from_monday() as usize, cx)
}

/// «lun».
pub fn short_weekday_name(from_monday: usize, cx: &App) -> String {
	weekday_name(from_monday, cx).chars().take(3).collect()
}

pub fn month_name(day: &impl Datelike, cx: &App) -> &'static str {
	MONTHS[usize::from(language(cx) == Language::Spanish)][day.month0() as usize]
}

/// «dic».
pub fn short_month_name(day: &impl Datelike, cx: &App) -> String {
	month_name(day, cx).chars().take(3).collect()
}

/// «12 dic».
pub fn short_day(day: &impl Datelike, cx: &App) -> String {
	let month = short_month_name(day, cx);
	match language(cx) {
		Language::English => format!("{month} {}", day.day()),
		Language::Spanish => format!("{} {month}", day.day()),
	}
}

/// «31 de diciembre».
pub fn day_and_month(day: &impl Datelike, cx: &App) -> String {
	let month = month_name(day, cx);
	match language(cx) {
		Language::English => format!("{month} {}", day.day()),
		Language::Spanish => format!("{} de {month}", day.day()),
	}
}

/// «9:47».
pub fn hour_and_minute(at: &impl Timelike) -> String {
	format!("{}:{:02}", at.hour(), at.minute())
}

/// The hour a time fell on: «9:47».
pub fn clock(at: SystemTime) -> String {
	local(at).map_or_else(String::new, |at| hour_and_minute(&at))
}

/// The day a time fell on: «12 dic».
pub fn on(at: SystemTime, cx: &App) -> String {
	local(at).map_or_else(String::new, |at| short_day(&at, cx))
}

/// How long ago, in the fewest words: «2 min», «9:00», «ayer», «3 días», «12 dic».
pub fn ago(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	if seconds < 60 {
		return self::now(cx).to_owned();
	}
	if seconds < 3600 {
		return minutes(seconds / 60, cx);
	}
	if local(at).is_none() || local(now).is_none() {
		return String::new();
	}
	match days_between(at, now) {
		0 => clock(at),
		1 => yesterday(cx).to_owned(),
		passed @ 2..=6 => days(passed, cx),
		_ => on(at, cx),
	}
}

/// As [`ago`], but with the name of the day from two days ago to `last`: «jueves».
pub fn ago_by_weekday(at: SystemTime, now: SystemTime, last: i32, cx: &App) -> String {
	match local(at) {
		Some(then) if (2..=last).contains(&days_between(at, now)) => weekday(&then, cx).to_owned(),
		_ => ago(at, now, cx),
	}
}

/// The same as [`ago`] inside a sentence: «hace 2 min», «a las 9:00», «ayer», «el 12 dic».
pub fn since(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let word = ago(at, now, cx);
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	match (seconds, days_between(at, now)) {
		(0..60, _) => just_now(cx).to_owned(),
		(60..3600, _) | (_, 2..=6) => time_ago(&word, cx),
		(_, 0) => at_time(&word, cx),
		(_, 1) => word,
		_ => on_day(&word, cx),
	}
}

/// A moment to come: «15:00» if it is today and «3 ene» if it isn't, and whether it is today.
pub fn when(at: SystemTime, now: SystemTime, cx: &App) -> Option<(String, bool)> {
	let (at, now) = (local(at)?, local(now)?);
	if at.date_naive() == now.date_naive() {
		Some((hour_and_minute(&at), true))
	} else {
		Some((short_day(&at, cx), false))
	}
}

/// How long something took: «31 min», «1 h 5 min», «41 s».
pub fn lasted(seconds: u64, cx: &App) -> String {
	match (seconds / 3600, seconds / 60 % 60) {
		(0, 0) => format!("{seconds} s"),
		(0, count) => minutes(count, cx),
		(count, 0) => hours(count, cx),
		(count, rest) => hours_and_minutes(count, rest, cx),
	}
}

/// How long a short run took, to the second: «1 min 12 s».
pub fn took(seconds: u64, cx: &App) -> String {
	let rest = seconds % 60;
	if (60..3600).contains(&seconds) && rest > 0 {
		format!("{} {rest} s", lasted(seconds, cx))
	} else {
		lasted(seconds, cx)
	}
}

/// Seconds with one decimal under ten, if it says something: «2,1 s», «2 s».
pub fn seconds(value: f32, cx: &App) -> String {
	if value >= 60. {
		return lasted(value as u64, cx);
	}
	let digits = usize::from(value < 10.);
	let number = format!("{value:.digits$}");
	let number = number.strip_suffix(".0").unwrap_or(&number);
	match language(cx) {
		Language::English => format!("{number} s"),
		Language::Spanish => format!("{} s", number.replace('.', ",")),
	}
}

#[cfg(test)]
mod tests {
	use std::time::Duration;

	use chrono::TimeZone;
	use gpui::TestAppContext;

	use super::*;
	use crate::text::set_language;

	#[gpui::test]
	fn the_further_back_the_less_is_said(cx: &mut TestAppContext) {
		// Noon of a Thursday, so that no change of the clocks moves a day.
		let noon = Local.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap();
		let now = SystemTime::from(noon);
		let back = |seconds: u64| now - Duration::from_secs(seconds);
		let day = 24 * 60 * 60;
		cx.update(|cx| {
			set_language(Language::Spanish, cx);
			let said = [30, 120, 3 * 3600, day, 3 * day, 19 * day].map(|it| ago(back(it), now, cx));
			assert_eq!(said, ["ahora", "2 min", "9:00", "ayer", "3 días", "12 dic"]);
			let said = [30, 3 * 3600, day, 19 * day].map(|it| since(back(it), now, cx));
			assert_eq!(said, ["ahora mismo", "a las 9:00", "ayer", "el 12 dic"]);
			assert_eq!(ago_by_weekday(back(6 * day), now, 6, cx), "viernes");
			assert_eq!(ago_by_weekday(back(7 * day), now, 6, cx), "24 dic");
			assert_eq!(ago_by_weekday(back(7 * day), now, 7, cx), "jueves");
			set_language(Language::English, cx);
			assert_eq!(ago(back(19 * day), now, cx), "Dec 12");
			assert_eq!(took(72, cx), "1 min 12 s");
		});
	}

	#[test]
	fn a_time_no_calendar_holds_says_nothing() {
		let beyond = UNIX_EPOCH + Duration::from_secs(u64::MAX / 4);
		assert_eq!(clock(beyond), "");
	}
}
