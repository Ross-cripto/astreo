//! What has been spent, when it comes back and how far it may go.

use std::time::SystemTime;

use astreo_engine::{
	AccountUse,
	project::{Datelike, Period, day_of},
};
use gpui::App;

use super::{Language, common::local, language, project, texts};

texts! {
	five_hours = "5 hours" / "5 horas";
	week = "Week" / "Semana";
	spent_of(window: &str, percent: &str) = "{window}: {percent} spent" / "{window}: {percent} gastado";
	tomorrow = "tomorrow" / "mañana";
	comes_back(when: &str) = "back {when}" / "vuelve {when}";
	lasts_until(when: &str) = "at this pace, only until {when}" / "a este ritmo, solo hasta {when}";
	stopped_until(when: &str) = "stopped until {when}" / "parado hasta {when}";
	stopped = "stopped" / "parado";
	tokens = "tokens" / "tokens";
	tokens_in(period: &str) = "tokens in {period}" / "tokens en {period}";
	tokens_in_all = "tokens in all" / "tokens en total";
	how_long = "How long" / "Cuánto tiempo";
	projects = "Projects" / "Proyectos";
	bots = "Bots" / "Bots";
	spent_by(name: &str, tokens: &str) = "{name}, {tokens} tokens" / "{name}, {tokens} de tokens";
	others[count] = "1 more" | "{count} more" / "Otro" | "Otros {count}";
	said_hours_ago[count] = "As of 1 hour ago" | "As of {count} hours ago" / "De hace 1 hora" | "De hace {count} horas";
	said_days_ago[count] = "As of 1 day ago" | "As of {count} days ago" / "De hace 1 día" | "De hace {count} días";
}

texts! {
	the_week = "The week" / "La semana";
	spent_this_week(percent: &str) = "Spent this week: {percent}" / "Gastado esta semana: {percent}";
	warns = "Warns" / "Avisa";
	stops = "Stops" / "Para";
	warns_of(agent: &str) = "{agent}: warns" / "{agent}: avisa";
	stops_of(agent: &str) = "{agent}: stops" / "{agent}: para";
	goes_on = "Go on when it renews" / "Seguir cuando se renueve";
	each_task = "Each task" / "Cada tarea";
	task_stops = "Tokens of a task: stops" / "Tokens de una tarea: para";
	no_cap = "No limit" / "Sin tope";
	same_failure = "Times with the same failure" / "Veces con el mismo fallo";
	times[count] = "1 time" | "{count} times" / "1 vez" | "{count} veces";
	tasks_at_once = "Tasks at once" / "Tareas a la vez";
	bots_at_once = "Bots at once" / "Bots a la vez";
	at_once(count: usize) = "{count} at once" / "{count} a la vez";
}

texts! {
	account_stopped(agent: &str) = "{agent} is stopped" / "{agent} está parado";
	account_stopped_until(agent: &str, when: &str) = "{agent} is stopped until {when}" / "{agent} está parado hasta {when}";
}

/// «42 %». It is never said to have got to where it has not.
pub fn percent(value: f32, cx: &App) -> String {
	let value = value.floor();
	match language(cx) {
		Language::English => format!("{value}%"),
		Language::Spanish => format!("{value} %"),
	}
}

/// «188,4 M». With its decimal, so what is beside it is seen to add up.
pub fn count(tokens: u64, cx: &App) -> String {
	match tokens {
		100_000_000..1_000_000_000 => {
			let millions = format!("{:.1}", tokens as f64 / 1e6);
			match language(cx) {
				Language::English => format!("{millions}M"),
				Language::Spanish => format!("{} M", millions.replace('.', ",")),
			}
		}
		_ => project::tokens(tokens, cx),
	}
}

pub fn in_period(period: Period, cx: &App) -> String {
	match period {
		Period::Week => tokens_in(project::week(cx), cx),
		Period::Month => tokens_in(project::month(cx), cx),
		Period::All => tokens_in_all(cx).to_owned(),
	}
}

/// A moment to come, said with what its distance asks for.
#[derive(Clone)]
pub struct Moment {
	/// «las 18:00», «mañana», «el lunes», «el 12 ene».
	pub until: String,
	/// «a las 18:00», «mañana», «el lunes», «el 12 ene».
	pub when: String,
}

pub fn moment(at: SystemTime, now: SystemTime, cx: &App) -> Moment {
	let (day, today) = (day_of(at), day_of(now));
	let far = (day - today).num_days();
	let name = match far {
		..=0 => return hour(at, cx),
		1 => {
			let tomorrow = tomorrow(cx).to_owned();
			return Moment {
				until: tomorrow.clone(),
				when: tomorrow,
			};
		}
		2..=6 => project::weekday(day, cx).to_owned(),
		_ if day.year() != today.year() && far > 60 => {
			format!("{} {}", project::short_day(day, cx), day.year())
		}
		_ => project::short_day(day, cx),
	};
	match language(cx) {
		Language::English => Moment {
			when: format!("on {name}"),
			until: name,
		},
		Language::Spanish => {
			let day = format!("el {name}");
			Moment {
				until: day.clone(),
				when: day,
			}
		}
	}
}

/// The same for what comes in a few hours, where the day says less than the hour.
pub fn hour(at: SystemTime, cx: &App) -> Moment {
	let (hour, text) = local(at)
		.map(|at| (at.hour(), format!("{}:{:02}", at.hour(), at.minute())))
		.unwrap_or_default();
	match language(cx) {
		Language::English => Moment {
			when: format!("at {text}"),
			until: text,
		},
		Language::Spanish => {
			let until = format!("{} {text}", if hour == 1 { "la" } else { "las" });
			Moment {
				when: format!("a {until}"),
				until,
			}
		}
	}
}

/// How long ago an agent said something, once it is old: it only says it while it works.
pub fn said_ago(at: SystemTime, now: SystemTime, cx: &App) -> Option<String> {
	match now.duration_since(at).ok()?.as_secs() as usize / 3600 {
		0 => None,
		hours @ 1..24 => Some(said_hours_ago(hours, cx)),
		hours => Some(said_days_ago(hours / 24, cx)),
	}
}

/// That no task of this agent works for now.
pub fn say_stopped(account: &AccountUse, agent: &str, now: SystemTime, cx: &App) -> String {
	match account.quota.week.and_then(|week| week.renews_at) {
		Some(at) => account_stopped_until(agent, &moment(at, now, cx).until, cx),
		None => account_stopped(agent, cx),
	}
}
