use std::time::SystemTime;

use astreo_engine::{browse::FileContent, project::Error};
use gpui::App;
use jiff::{ToSpan, ZonedDateTime, civil::Weekday};

use super::{
	Language,
	common::{ago, day, local, yesterday},
	language, texts,
};

texts! {
	files = "Files" / "Archivos";
	history = "History" / "Historial";
	branch = "Branch" / "Rama";
	no_branch = "No branch" / "Sin rama";
	the_file = "The file in sight" / "El archivo abierto";
	the_commit = "The change" / "El cambio";
	filter = "Filter files" / "Filtrar archivos";
	whole = "The file" / "El archivo";
	changed = "Only what changed" / "Solo lo que cambió";
	authors = "Which task wrote each line" / "Qué tarea escribió cada línea";
	close_file(name: &str) = "Close {name}" / "Cerrar {name}";
	back = "Back to the files" / "Volver a los archivos";
	ask_lines = "Ask for a change in these lines" / "Pedir un cambio en estas líneas";
	which_task = "Who to ask" / "A quién se lo pides";
	ask_commit = "Ask about this change, or to undo it" / "Pregunta por este cambio, o pide que lo deshaga";
	show_lines[count] = "Show 1 unchanged line" | "Show {count} unchanged lines" / "Enseñar 1 línea igual" | "Enseñar {count} líneas iguales";
	two_columns = "See in two columns" / "Ver en dos columnas";
	one_column = "See in one column" / "Ver en una columna";
	you = "You" / "Tú";
	not_committed = "Not in any commit" / "En ningún commit";
	more_files(count: usize) = "{count} more" / "{count} más";

	no_match = "No file is called that" / "Ningún archivo se llama así";
	no_files = "There are no files" / "No hay archivos";
	no_history = "There are no commits yet" / "Todavía no hay commits";
	no_files_in_commit = "This commit has no files" / "Este commit no tiene archivos";
	no_lines = "No line changed" / "No cambió ninguna línea";
	empty = "This file is empty" / "Este archivo está vacío";
	binary(size: &str) = "It is not text · {size}" / "No es texto · {size}";
	too_big(size: &str) = "It is too big to show · {size}" / "Es demasiado grande para enseñarlo · {size}";
	link(target: &str) = "A link to {target}" / "Un enlace a {target}";
	submodule = "Another repository" / "Otro repositorio";
	broken_image = "This image can't be shown" / "Esta imagen no se puede enseñar";

	no_git = "git is not installed" / "git no está instalado";
	not_a_repository = "This folder is not in git" / "Esta carpeta no está en git";
	not_owned = "This folder belongs to another user of the computer" / "Esta carpeta es de otro usuario del ordenador";
	not_found = "It is not there any more" / "Ya no está";
	outside = "It is out of the project's folder" / "Está fuera de la carpeta del proyecto";
	timed_out = "It took too long to read" / "Tardó demasiado en leerse";
	failed = "It could not be read" / "No se ha podido leer";

	today = "Today" / "Hoy";
	the_day_before = "Yesterday" / "Ayer";
	this_week = "This week" / "Esta semana";
	before = "Before" / "Antes";
	since(time: &str) = "{time} ago" / "hace {time}";
	at_hour(day: &str, hour: &str) = "{day} at {hour}" / "{day} a las {hour}";

	monday = "Monday" / "lunes";
	tuesday = "Tuesday" / "martes";
	wednesday = "Wednesday" / "miércoles";
	thursday = "Thursday" / "jueves";
	friday = "Friday" / "viernes";
	saturday = "Saturday" / "sábado";
	sunday = "Sunday" / "domingo";
}

pub fn say(error: &Error, cx: &App) -> &'static str {
	match error {
		Error::NoGit => no_git(cx),
		Error::NotARepository => not_a_repository(cx),
		Error::NotOwned => not_owned(cx),
		Error::NotFound => not_found(cx),
		Error::Outside => outside(cx),
		Error::TimedOut => timed_out(cx),
		Error::Failed(_) => failed(cx),
	}
}

/// What to say of a file that has no lines to show.
pub fn instead(content: &FileContent, cx: &App) -> String {
	match content {
		FileContent::Text { .. } => empty(cx).to_owned(),
		FileContent::Image(_) => broken_image(cx).to_owned(),
		FileContent::Binary { size } => binary(&weight(*size, cx), cx),
		FileContent::TooBig { size } => too_big(&weight(*size, cx), cx),
		FileContent::Link { target } => link(target, cx),
		FileContent::Submodule => submodule(cx).to_owned(),
	}
}

/// «12 KB», «3,4 MB».
pub fn weight(bytes: u64, cx: &App) -> String {
	const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
	if bytes < 1000 {
		return format!("{bytes} B");
	}
	let (mut value, mut unit) = (bytes as f64 / 1000., 0);
	while value >= 999.5 && unit + 1 < UNITS.len() {
		(value, unit) = (value / 1000., unit + 1);
	}
	let digits = usize::from(unit > 0 && value < 99.95);
	let number = format!("{value:.digits$}");
	match language(cx) {
		Language::English => format!("{number} {}", UNITS[unit]),
		Language::Spanish => format!("{} {}", number.replace('.', ","), UNITS[unit]),
	}
}

/// The part of a history some commits go in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Age {
	Today,
	Yesterday,
	ThisWeek,
	Before,
}

impl Age {
	pub fn of(at: SystemTime, now: SystemTime) -> Self {
		let (Some(at), Some(now)) = (local(at), local(now)) else {
			return Self::Before;
		};
		let (at, now) = (at.date(), now.date());
		let monday = now - i64::from(now.weekday().to_monday_zero_offset()).days();
		if at >= now {
			Self::Today
		} else if at == now - 1.day() {
			Self::Yesterday
		} else if at >= monday {
			Self::ThisWeek
		} else {
			Self::Before
		}
	}

	pub fn name(self, cx: &App) -> &'static str {
		match self {
			Self::Today => today(cx),
			Self::Yesterday => the_day_before(cx),
			Self::ThisWeek => this_week(cx),
			Self::Before => before(cx),
		}
	}
}

/// When a commit was made, next to others of its [`Age`]: «2 min», «16:40», «lunes», «26 dic».
pub fn when(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let Some(day) = local(at) else {
		return String::new();
	};
	match Age::of(at, now) {
		Age::Today => ago(at, now, cx),
		Age::Yesterday => hour(&day),
		Age::ThisWeek => weekday(&day, cx).to_owned(),
		Age::Before => date(&day, now, cx),
	}
}

/// The same when it is alone: «hace 2 min», «ayer a las 16:40», «26 dic a las 9:00».
pub fn since_when(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let Some(day) = local(at) else {
		return String::new();
	};
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	let named = match Age::of(at, now) {
		_ if seconds < 60 => return ago(at, now, cx),
		_ if seconds < 3600 => return since(&ago(at, now, cx), cx),
		Age::Today => return at_hour(&today(cx).to_lowercase(), &hour(&day), cx),
		Age::Yesterday => yesterday(cx).to_owned(),
		Age::ThisWeek => weekday(&day, cx).to_owned(),
		Age::Before => date(&day, now, cx),
	};
	at_hour(&named, &hour(&day), cx)
}

fn hour(at: &ZonedDateTime) -> String {
	format!("{}:{:02}", at.hour(), at.minute())
}

/// With its year when it is not this one.
fn date(at: &ZonedDateTime, now: SystemTime, cx: &App) -> String {
	let this_year = local(now).is_some_and(|now| now.year() == at.year());
	if this_year {
		day(at, cx)
	} else {
		format!("{} {}", day(at, cx), at.year())
	}
}

fn weekday(at: &ZonedDateTime, cx: &App) -> &'static str {
	match at.weekday() {
		Weekday::Monday => monday(cx),
		Weekday::Tuesday => tuesday(cx),
		Weekday::Wednesday => wednesday(cx),
		Weekday::Thursday => thursday(cx),
		Weekday::Friday => friday(cx),
		Weekday::Saturday => saturday(cx),
		Weekday::Sunday => sunday(cx),
	}
}
