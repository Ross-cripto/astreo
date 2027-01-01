use std::time::SystemTime;

use gpui::App;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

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

/// How long ago, in the fewest words: «2 min», «9:00», «ayer», «3 días», «12 dic».
pub fn ago(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	if seconds < 60 {
		return self::now(cx).to_owned();
	}
	if seconds < 3600 {
		return minutes(seconds / 60, cx);
	}
	let (Some(at), Some(now)) = (local(at), local(now)) else {
		return String::new();
	};
	let passed = now
		.date()
		.since(at.date())
		.map_or(0, |span| span.get_days());
	match passed {
		0 => format!("{}:{:02}", at.hour(), at.minute()),
		1 => yesterday(cx).to_owned(),
		2..=6 => days(passed, cx),
		_ => day(&at, cx),
	}
}

/// The same inside a sentence: «hace 2 min», «a las 9:00», «ayer», «el 12 dic».
pub fn since(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let word = ago(at, now, cx);
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	let days = local(at)
		.zip(local(now))
		.and_then(|(at, now)| now.date().since(at.date()).ok())
		.map_or(0, |span| span.get_days());
	match (seconds, days) {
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
	if at.date() == now.date() {
		Some((format!("{}:{:02}", at.hour(), at.minute()), true))
	} else {
		Some((day(&at, cx), false))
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

/// «200K» for tokens.
pub fn thousands(count: u64) -> String {
	match count {
		1_000_000.. => format!("{}M", count / 1_000_000),
		1_000.. => format!("{}K", count / 1_000),
		_ => count.to_string(),
	}
}

/// The day a time fell on: «12 dic».
pub fn on(at: SystemTime, cx: &App) -> String {
	local(at).map_or_else(String::new, |at| day(&at, cx))
}

pub(super) fn local(time: SystemTime) -> Option<ZonedDateTime> {
	let time = Timestamp::try_from(time).ok()?;
	Some(time.to_zoned_datetime(TimeZone::system()))
}

pub(super) fn day(at: &ZonedDateTime, cx: &App) -> String {
	const ENGLISH: [&str; 12] = [
		"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
	];
	const SPANISH: [&str; 12] = [
		"ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
	];
	let month = at.month() as usize - 1;
	match language(cx) {
		Language::English => format!("{} {}", ENGLISH[month], at.day()),
		Language::Spanish => format!("{} {}", at.day(), SPANISH[month]),
	}
}
