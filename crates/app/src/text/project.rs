use std::time::SystemTime;

use astreo_engine::{
	forge,
	project::{Datelike, Day, day_of},
};
use gpui::App;

use super::{Language, common, language, texts};

texts! {
	summary = "Overview" / "Resumen";
	tasks = "Tasks" / "Tareas";
	code = "Code" / "Código";
	harness = "Harness" / "Harness";
	settings_of(project: &str) = "Settings of {project}" / "Ajustes de {project}";
	tasks_waiting[count] = "Tasks, 1 waits for you" | "Tasks, {count} wait for you" / "Tareas, 1 te espera" | "Tareas, {count} te esperan";

	rename = "Rename" / "Cambiar el nombre";
	show_in_finder = "Show in Finder" / "Mostrar en el Finder";
	show_folder = "Show its folder" / "Mostrar su carpeta";
	remove = "Remove from Astreo" / "Quitar de Astreo";
	name_of_project = "Name of the project" / "Nombre del proyecto";
	rename_do = "Rename" / "Cambiar";
	remove_question(project: &str) = "Remove {project} from Astreo?" / "¿Quitar {project} de Astreo?";
	remove_keeps = "Its folder stays as it is. Its tasks and what they spent are forgotten." / "Su carpeta se queda como está. Se olvidan sus tareas y lo que gastaron.";
	remove_do = "Remove" / "Quitar";
	cancel = "Cancel" / "Cancelar";

	since_when = "Since when" / "De cuándo";
	week = "7 days" / "7 días";
	month = "30 days" / "30 días";
	all = "All" / "Todo";
	as_table = "See it as a table" / "Verlo en tabla";
	as_charts = "See it as charts" / "Verlo en gráficas";
	tokens_spent = "Tokens spent" / "Tokens gastados";
	more_than(percent: &str, days: i64) = "{percent}% more than the {days} days before" / "{percent} % más que los {days} días anteriores";
	less_than(percent: &str, days: i64) = "{percent}% less than the {days} days before" / "{percent} % menos que los {days} días anteriores";
	same_as(days: i64) = "The same as the {days} days before" / "Lo mismo que los {days} días anteriores";
	tasks_finished = "Tasks finished" / "Tareas terminadas";
	without_changes[count] = "1 without asking for changes" | "{count} without asking for changes" / "1 sin pedir cambios" | "{count} sin pedir cambios";
	work_time = "Working time" / "Tiempo de trabajo";
	work_hours = "Hours of work" / "Horas de trabajo";
	per_task(time: &str) = "{time} per task" / "{time} por tarea";
	lines_of_code = "Lines of code" / "Líneas de código";
	in_one_file = "in 1 file" / "en 1 archivo";
	in_many_files(count: &str) = "in {count} files" / "en {count} archivos";
	where_spent = "Where they went" / "En qué tareas se han ido";
	other_tasks[count] = "1 more task" | "{count} more tasks" / "Otra tarea" | "Otras {count} tareas";
	discarded = "discarded" / "descartada";
	lines_by_day = "Lines of code by day" / "Líneas de código por día";
	lines_by_week = "Lines of code by week" / "Líneas de código por semana";
	lines_by_month = "Lines of code by month" / "Líneas de código por mes";
	added = "added" / "añadidas";
	removed = "removed" / "quitadas";
	total = "Total" / "Total";
	day = "Day" / "Día";
	tokens_said(day: &str, tokens: &str) = "{day}: {tokens} tokens" / "{day}: {tokens} de tokens";
	lines_said(day: &str, added: &str, removed: &str) = "{day}: {added} lines added and {removed} removed" / "{day}: {added} líneas añadidas y {removed} quitadas";
	week_of(day: &str) = "week of {day}" / "semana del {day}";
	first_bar = "The first task draws the first bar" / "La primera tarea dibuja la primera barra";
	new_task = "New task" / "Nueva tarea";
	today = "today" / "hoy";
	nothing_these_days = "Nothing in these days" / "Nada en estos días";

	no_repository = "The folder does not use git" / "La carpeta no usa git";
	no_git = "git is not installed" / "Falta el programa git";
	no_folder = "The folder is not there" / "La carpeta no está";
	no_lines = "git did not answer" / "git no ha respondido";

	your_turn = "Your turn" / "Te toca";
	working = "Working" / "Trabajando";
	paused = "Paused" / "En pausa";
	sent = "Sent" / "Enviadas";
	done = "Done" / "Terminadas";
	closed = "Closed" / "Cerradas";
	see_all = "See all" / "Ver todas";
	see_fewer = "See fewer" / "Ver menos";
	read_changes = "Read the changes" / "Leer los cambios";
	read_plan = "Read the plan" / "Leer el plan";
	answer = "Answer" / "Responder";
	close_it = "Close it" / "Dar por cerrada";
	missing_key = "Missing key" / "Falta la clave";
	add_key = "Add" / "Añadir";
	what_now(project: &str) = "What shall we do in {project}?" / "¿Qué hacemos en {project}?";
	copy_of(branch: &str) = "new copy of {branch}" / "copia nueva de {branch}";
	who_does_it = "Who does it" / "Quién la hace";
	closed_by_itself = "Closed by itself" / "Se cerró sola";
	was_discarded = "Discarded" / "Descartada";

	see_pull_request = "See the PR" / "Ver el PR";
	merged_closes(day: &str) = "PR merged, closes by itself {day}" / "PR mezclado, se cierra sola {day}";
	merged = "PR merged" / "PR mezclado";
	pr_open = "PR open" / "PR abierto";
	pr_draft = "PR as a draft" / "PR en borrador";
	pr_closed = "PR closed without merging" / "PR cerrado sin mezclar";
	pr_changes = "They ask for changes in the PR" / "Piden cambios en el PR";
	pr_conflicts = "The PR conflicts with its base" / "El PR choca con su rama base";
	pr_approved = "PR approved" / "PR aprobado";
	pr_failing[count] = "1 check of the PR fails" | "{count} checks of the PR fail" / "Falla 1 comprobación del PR" | "Fallan {count} comprobaciones del PR";
	pr_to_answer[count] = "1 comment to answer in the PR" | "{count} comments to answer in the PR" / "1 comentario por responder en el PR" | "{count} comentarios por responder en el PR";
	no_project_folder = "The folder of the project is not there" / "La carpeta del proyecto no está";
	tomorrow = "tomorrow" / "mañana";

	gh_missing = "GitHub's gh is not installed" / "Falta el programa gh de GitHub";
	gh_signed_out = "gh has no session in GitHub" / "gh no tiene sesión en GitHub";
	gh_denied = "GitHub does not let you see it" / "GitHub no te deja verlo";
	gh_offline = "No connection with GitHub" / "Sin conexión con GitHub";
	gh_busy = "GitHub asks to wait a while" / "GitHub pide esperar un rato";
	gh_slow = "GitHub does not answer" / "GitHub no responde";
	gh_failed = "GitHub could not be read" / "No se ha podido leer GitHub";
}

const ENGLISH_DAYS: [&str; 7] = [
	"Monday",
	"Tuesday",
	"Wednesday",
	"Thursday",
	"Friday",
	"Saturday",
	"Sunday",
];
const SPANISH_DAYS: [&str; 7] = [
	"lunes",
	"martes",
	"miércoles",
	"jueves",
	"viernes",
	"sábado",
	"domingo",
];
const ENGLISH_MONTHS: [&str; 12] = [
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
];
const SPANISH_MONTHS: [&str; 12] = [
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
];

pub(super) fn weekday(day: Day, cx: &App) -> &'static str {
	let index = day.weekday().num_days_from_monday() as usize;
	match language(cx) {
		Language::English => ENGLISH_DAYS[index],
		Language::Spanish => SPANISH_DAYS[index],
	}
}

fn month_name(day: Day, cx: &App) -> &'static str {
	let index = day.month0() as usize;
	match language(cx) {
		Language::English => ENGLISH_MONTHS[index],
		Language::Spanish => SPANISH_MONTHS[index],
	}
}

/// «2 dic».
pub fn short_day(day: Day, cx: &App) -> String {
	let month: String = month_name(day, cx).chars().take(3).collect();
	match language(cx) {
		Language::English => format!("{month} {}", day.day()),
		Language::Spanish => format!("{} {month}", day.day()),
	}
}

/// «miércoles 2».
pub fn day_title(day: Day, cx: &App) -> String {
	format!("{} {}", weekday(day, cx), day.day())
}

/// «miércoles 2 de diciembre».
pub fn full_day(day: Day, cx: &App) -> String {
	match language(cx) {
		Language::English => {
			format!(
				"{}, {} {}",
				weekday(day, cx),
				month_name(day, cx),
				day.day()
			)
		}
		Language::Spanish => {
			format!(
				"{} {} de {}",
				weekday(day, cx),
				day.day(),
				month_name(day, cx)
			)
		}
	}
}

/// «dic», or «ene 2027» where a year starts.
pub fn short_month(day: Day, cx: &App) -> String {
	let month: String = month_name(day, cx).chars().take(3).collect();
	if day.month0() == 0 {
		format!("{month} {}", day.year())
	} else {
		month
	}
}

/// «diciembre de 2026».
pub fn full_month(day: Day, cx: &App) -> String {
	match language(cx) {
		Language::English => format!("{} {}", month_name(day, cx), day.year()),
		Language::Spanish => format!("{} de {}", month_name(day, cx), day.year()),
	}
}

/// «Del 2 al 31 de diciembre».
pub fn range(from: Day, to: Day, cx: &App) -> String {
	let (first, last) = (month_name(from, cx), month_name(to, cx));
	let years = from.year() != to.year();
	match language(cx) {
		Language::English if from == to => format!("{last} {}", to.day()),
		Language::English if years => format!(
			"{first} {}, {} to {last} {}, {}",
			from.day(),
			from.year(),
			to.day(),
			to.year()
		),
		Language::English if from.month() == to.month() => {
			format!("{last} {} to {}", from.day(), to.day())
		}
		Language::English => format!("{first} {} to {last} {}", from.day(), to.day()),
		Language::Spanish if from == to => format!("{} de {last}", to.day()),
		Language::Spanish if years => format!(
			"Del {} de {first} de {} al {} de {last} de {}",
			from.day(),
			from.year(),
			to.day(),
			to.year()
		),
		Language::Spanish if from.month() == to.month() => {
			format!("Del {} al {} de {last}", from.day(), to.day())
		}
		Language::Spanish => {
			format!("Del {} de {first} al {} de {last}", from.day(), to.day())
		}
	}
}

/// «+1.046» without its sign.
pub fn grouped(count: u64, cx: &App) -> String {
	let digits = count.to_string();
	let mark = match language(cx) {
		Language::English => ',',
		Language::Spanish => '.',
	};
	let mut text = String::new();
	for (index, digit) in digits.chars().enumerate() {
		if index > 0 && (digits.len() - index).is_multiple_of(3) {
			text.push(mark);
		}
		text.push(digit);
	}
	text
}

/// «4.820 M», «690 M», «48,2 M», «24 K» or «310».
pub fn tokens(count: u64, cx: &App) -> String {
	match count {
		100_000_000.. => unit(grouped((count + 500_000) / 1_000_000, cx), "M", cx),
		100_000.. => {
			let tenths = (count + 50_000) / 100_000;
			unit(decimal(tenths as f32 / 10., 1, cx), "M", cx)
		}
		1_000.. => unit(((count + 500) / 1_000).to_string(), "K", cx),
		_ => count.to_string(),
	}
}

/// Beside a line of the chart, where the figure is round: «4 M», «2,5 M», «250 K».
pub fn round_tokens(count: f32, cx: &App) -> String {
	let short = |count: f32| {
		let digits = usize::from((count - count.round()).abs() > 0.01);
		decimal(count, digits, cx)
	};
	if count >= 1e9 {
		unit(grouped((count / 1_000_000.).round() as u64, cx), "M", cx)
	} else if count >= 1_000_000. {
		unit(short(count / 1_000_000.), "M", cx)
	} else if count >= 1_000. {
		unit(short(count / 1_000.), "K", cx)
	} else {
		format!("{count:.0}")
	}
}

pub fn in_files(count: usize, cx: &App) -> String {
	match count {
		1 => in_one_file(cx).to_owned(),
		_ => in_many_files(&grouped(count as u64, cx), cx),
	}
}

/// The lines added and removed in large: whole, or «732 K» and «21 K» when they would not fit.
pub fn lines_changed(added: u64, removed: u64, cx: &App) -> (String, String) {
	let long = added.max(removed) >= 100_000;
	let short = |count: u64| {
		if long && count >= 1_000 {
			unit(grouped((count + 500) / 1_000, cx), "K", cx)
		} else {
			grouped(count, cx)
		}
	};
	(format!("+{}", short(added)), format!("−{}", short(removed)))
}

/// Beside a line of the chart of lines of code, which has room for five figures: «1.000», «25 K».
pub fn round_lines(count: f32, cx: &App) -> String {
	if count >= 10_000. {
		round_tokens(count, cx)
	} else {
		grouped(count as u64, cx)
	}
}

fn decimal(number: f32, digits: usize, cx: &App) -> String {
	let number = format!("{number:.digits$}");
	match language(cx) {
		Language::English => number,
		Language::Spanish => number.replace('.', ","),
	}
}

fn unit(number: String, unit: &str, cx: &App) -> String {
	match language(cx) {
		Language::English => format!("{number}{unit}"),
		Language::Spanish => format!("{number} {unit}"),
	}
}

/// How what was spent compares with the same days before.
pub fn compared(now: u64, before: u64, days: i64, cx: &App) -> String {
	let percent = (now.abs_diff(before) * 200 / before.max(1)).div_ceil(2);
	match percent {
		0 => same_as(days, cx),
		_ if now > before => more_than(&grouped(percent, cx), days, cx),
		_ => less_than(&grouped(percent, cx), days, cx),
	}
}

/// When a task was closed: the day of the last ones has its name.
pub fn closed_at(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let day = day_of(at);
	match (day_of(now) - day).num_days() {
		2..=7 => weekday(day, cx).to_owned(),
		_ => common::ago(at, now, cx),
	}
}

/// The days that are left have a name while they are few: «hoy», «mañana», «el sábado», «el 2 dic».
pub fn closes_on(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let day = day_of(at);
	match ((day - day_of(now)).num_days(), language(cx)) {
		(..=0, _) => today(cx).to_owned(),
		(1, _) => tomorrow(cx).to_owned(),
		(2..=6, Language::English) => format!("on {}", weekday(day, cx)),
		(2..=6, Language::Spanish) => format!("el {}", weekday(day, cx)),
		(_, Language::English) => format!("on {}", short_day(day, cx)),
		(_, Language::Spanish) => format!("el {}", short_day(day, cx)),
	}
}

/// Why there is nothing of GitHub. A project that is somewhere else has nothing to say.
pub fn forge_problem(error: &forge::Error, cx: &App) -> Option<&'static str> {
	use forge::Error;
	Some(match error {
		Error::NoGit | Error::NoRemote | Error::NotGitHub { .. } => return None,
		Error::NotInstalled => gh_missing(cx),
		Error::SignedOut => gh_signed_out(cx),
		Error::NoPermission => gh_denied(cx),
		Error::Offline => gh_offline(cx),
		Error::RateLimited => gh_busy(cx),
		Error::TimedOut => gh_slow(cx),
		_ => gh_failed(cx),
	})
}

/// Why there are no lines of code to count.
pub fn lines_problem(error: &astreo_engine::project::Error, cx: &App) -> &'static str {
	use astreo_engine::project::Error;
	match error {
		Error::NotARepository => no_repository(cx),
		Error::NoGit => no_git(cx),
		Error::NotFound => no_folder(cx),
		_ => no_lines(cx),
	}
}
