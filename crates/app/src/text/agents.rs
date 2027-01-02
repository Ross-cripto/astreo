//! Agents for one job, and where more are found.

use std::time::SystemTime;

use astreo_engine::{Concern, Included, NotLooked, Specialist, Title, When};
use gpui::App;
use jiff::{Timestamp, tz::TimeZone};

use super::{Language, common, language, texts};

texts! {
	agents = "Agents" / "Agentes";
	one_thing = "Bots that do one thing well" / "Bots que saben hacer una sola cosa";
	swap = "Swap it for another" / "Cambiarlo por otro";
	find_another = "Find another" / "Buscar otro";
	stop_using = "Stop using it" / "Quitarlo";
	where_to_find = "In the marketplace or on your machines" / "En el marketplace o en tus máquinas";
	comes_with = "Comes with Astreo" / "Viene de serie";
	times[count] = "1 time" | "{count} times" / "1 vez" | "{count} veces";
	looking_at(task: &str) = "Looking at {task}" / "Mirando {task}";
	what_they_saw = "What they have seen" / "Lo que han visto";
	fixed = "fixed" / "arreglado";
	asks_you = "asks you" / "te lo pregunta";
	when_it_comes = "When it comes" / "Cuándo viene";

	signed_out = "I couldn't look: you are not signed in" / "No he podido mirar: no tienes la sesión iniciada";
	nothing_left = "I couldn't look: there is nothing left to spend" / "No he podido mirar: no queda nada que gastar";
	too_long = "I didn't finish in time" / "No he terminado a tiempo";
	not_looked = "I couldn't look" / "No he podido mirar";

	bring_yours = "Bring the agents you already have" / "Trae los agentes que ya tienes";
	choose_which = "Choose which" / "Elegir cuáles";
	or_start = "Or start with the ones that come with it" / "O empieza con los de serie";
	another = "Another" / "Otro";
	from_the_market = "The ones in the marketplace" / "Los del marketplace";

	marketplace = "Marketplace" / "Marketplace";
	worries = "What worries you? For example, that the site is slow" / "¿Qué te preocupa? Por ejemplo, que la web vaya lenta";
	for_project(project: &str) = "For {project}" / "Para {project}";
	try_it(name: &str) = "Try {name}" / "Probar a {name}";
	you_have[count] = "You have 1" | "You have {count}" / "Ya tienes 1" | "Ya tienes {count}";
	yours_already = "The ones you have" / "Los que ya tienes";
	on_mac_and_pc = "On your Mac and the PC, ready to use" / "En tu Mac y en el PC, listos para usar";
	on_mac = "On your Mac, ready to use" / "En tu Mac, listos para usar";
	on_pc = "On your PC, ready to use" / "En tu PC, listos para usar";
	not_here = "Not the one you want?" / "¿No está el que buscas?";
	tell_helper = "Tell Ayudante and it makes it" / "Cuéntaselo a Ayudante y te lo hace";
	unbroken = "So nothing breaks" / "Que no se rompa nada";
	safe = "So nobody gets in" / "Que no se cuele nadie";
	pleasant = "So it is a pleasure to use" / "Que dé gusto usarlo";
	see_all = "See all" / "Ver todos";
	see_fewer = "See fewer" / "Ver menos";
	add = "Add" / "Añadir";
	you_have_it = "You have it" / "Lo tienes";
	nothing_matches = "Nothing matches" / "Nada coincide";

	instead_of(name: &str) = "Use it instead of {name}" / "Ponerlo en lugar de {name}";
	tried_on(task: &str) = "Tried on {task}" / "Probado con {task}";
	other_task = "Another task" / "Otra tarea";
	failures_found = "Failures they found" / "Fallos que encontraron";
	time_taken = "Time they took" / "Lo que tardaron";
	may_touch = "What it may touch" / "Qué puede tocar";
	reads_code = "Read the code of the task" / "Leer el código de la tarea";
	runs_tests = "Run the tests, on a copy" / "Pasar las pruebas, en una copia";
	changes_nothing = "Can't change your files" / "No puede cambiar tus archivos";
	stays_offline = "Can't go online or see your keys" / "No puede salir a internet ni ver tus claves";
	read_instructions = "Read its instructions" / "Leer sus instrucciones";
	asks_to_use(tools: &str) = "Asks to use {tools}" / "Pide usar {tools}";
	asks_for_model(model: &str) = "Asks for {model}" / "Pide el modelo {model}";

	you_had = "You already have them" / "Ya los tienes";
	look_again = "Look again" / "Volver a mirar";
	by_name = "Search by name or by what it does" / "Buscar por nombre o por lo que hace";
	everywhere = "All" / "Todos";
	which_machine = "Which machine" / "De qué máquina";
	in_use = "In use" / "Lo usas";
	use_it = "Use" / "Usar";
	use_newest = "Use the newest" / "Usar el más nuevo";
	see_differences = "See what differs" / "Ver en qué cambian";
	same_in_both = "They say the same" / "Dicen lo mismo";
	files_unread[count] = "1 file could not be read" | "{count} files could not be read" / "1 archivo no se pudo leer" | "{count} archivos no se pudieron leer";
	looking = "Looking…" / "Mirando…";
	none_there = "There are no agents in those folders" / "No hay agentes en esas carpetas";
	no_tools = "Claude Code, Codex and Cursor are not on this computer" / "En este equipo no están Claude Code, Codex ni Cursor";

	bring_them_question = "Shall I bring your agents?" / "¿Traigo tus agentes?";
	only_read = "I only read them." / "Solo los leo.";
	not_now = "Not now" / "Ahora no";
	bring_them = "Bring them" / "Traerlos";

	today = "today" / "hoy";
}

pub fn in_places(count: usize, cx: &App) -> String {
	match (language(cx), count) {
		(Language::English, 2) => "It is in two places".into(),
		(Language::English, _) => format!("It is in {count} places"),
		(Language::Spanish, 2) => "Está en dos sitios".into(),
		(Language::Spanish, _) => format!("Está en {count} sitios"),
	}
}

pub fn included_name(which: Included, cx: &App) -> &'static str {
	let (english, spanish) = match which {
		Included::Reviewer => ("Reviewer", "Revisor"),
		Included::Security => ("Security", "Seguridad"),
		Included::Interface => ("Interface", "Interfaz"),
		Included::Tests => ("Tests", "Pruebas"),
		Included::Documentation => ("Documentation", "Documentación"),
		Included::Performance => ("Performance", "Rendimiento"),
	};
	pick(english, spanish, cx)
}

fn included_summary(which: Included, cx: &App) -> &'static str {
	let (english, spanish) = match which {
		Included::Reviewer => ("Looks for mistakes", "Busca fallos"),
		Included::Security => ("Access, payments and keys", "Accesos, pagos y claves"),
		Included::Interface => ("What people see", "Lo que se ve"),
		Included::Tests => ("The missing tests", "Las pruebas que faltan"),
		Included::Documentation => ("Easy to understand", "Que se entienda"),
		Included::Performance => ("What got slow", "Lo que va lento"),
	};
	pick(english, spanish, cx)
}

fn included_pitch(which: Included, cx: &App) -> &'static str {
	let (english, spanish) = match which {
		Included::Reviewer => (
			"Looks for mistakes in what changed",
			"Busca fallos en lo que ha cambiado",
		),
		Included::Security => (
			"Checks access, payments and keys",
			"Mira accesos, pagos y claves",
		),
		Included::Interface => (
			"Looks at how what changed is seen",
			"Mira cómo se ve lo que ha cambiado",
		),
		Included::Tests => (
			"Writes the tests a task is missing",
			"Escribe las pruebas que le faltan a la tarea",
		),
		Included::Documentation => (
			"So messages and notes are understood",
			"Que los avisos y las notas se entiendan",
		),
		Included::Performance => (
			"Says what got slower, and why",
			"Dice qué va más lento, y por qué",
		),
	};
	pick(english, spanish, cx)
}

fn pick(english: &'static str, spanish: &'static str, cx: &App) -> &'static str {
	match language(cx) {
		Language::English => english,
		Language::Spanish => spanish,
	}
}

pub fn name(title: &Title, cx: &App) -> String {
	match title {
		Title::Included(which) => included_name(*which, cx).into(),
		Title::Own { name, .. } => name.clone(),
	}
}

/// What it does, in a few words.
pub fn summary(title: &Title, cx: &App) -> String {
	match title {
		Title::Included(which) => included_summary(*which, cx).into(),
		Title::Own { summary, .. } => summary.clone(),
	}
}

/// What it does, where there is room for a sentence.
pub fn pitch(title: &Title, cx: &App) -> String {
	match title {
		Title::Included(which) => included_pitch(*which, cx).into(),
		Title::Own { summary, pitch, .. } => pitch.as_ref().unwrap_or(summary).clone(),
	}
}

pub fn name_of(agent: &Specialist, cx: &App) -> String {
	name(&agent.title, cx)
}

/// The name of the one that said something, which may be gone.
pub fn named(name: &str, included: Option<Included>, cx: &App) -> String {
	included.map_or_else(|| name.to_owned(), |which| included_name(which, cx).into())
}

/// When an agent comes, at the side of what it does, which says part of it.
pub fn comes(agent: &Specialist, cx: &App) -> &'static str {
	let about = |key: &str| agent.listing.as_deref() == Some(key);
	match agent.when() {
		When::Touches(Concern::Access) if about("security") => pick(
			"Only if the task touches them",
			"Solo si la tarea los toca",
			cx,
		),
		When::Touches(Concern::Data) if about("data") => {
			pick("Only if its shape changes", "Solo si cambia su forma", cx)
		}
		when => comes_when(when, cx),
	}
}

/// The same with nothing at its side.
pub fn comes_when(when: When, cx: &App) -> &'static str {
	let (english, spanish) = match when {
		When::AfterEach => ("After each task", "Al terminar cada tarea"),
		When::Touches(Concern::Access) => (
			"If it touches access, payments or keys",
			"Si toca accesos, pagos o claves",
		),
		When::Touches(Concern::Seen) => ("If what is seen changes", "Si cambia lo que se ve"),
		When::Touches(Concern::Data) => (
			"If the shape of the data changes",
			"Si cambia la forma de los datos",
		),
		When::Called => ("When you call it", "Cuando lo llamas"),
	};
	pick(english, spanish, cx)
}

/// What one that looks at a task does, until it says something.
pub fn looks(cx: &App) -> &'static str {
	pick("Looking at it", "Mirándolo", cx)
}

/// Why one that was called said nothing.
pub fn not_looked_because(why: NotLooked, cx: &App) -> &'static str {
	match why {
		NotLooked::SignedOut => signed_out(cx),
		NotLooked::NothingLeft => nothing_left(cx),
		NotLooked::TooLong => too_long(cx),
		NotLooked::Failed => not_looked(cx),
	}
}

/// When a file was last changed: «hoy», «ayer», «lunes», «12 dic».
pub fn changed(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let date = |time: SystemTime| {
		let time = Timestamp::try_from(time).ok()?;
		Some(time.to_zoned_datetime(TimeZone::system()).date())
	};
	let (Some(then), Some(today_is)) = (date(at), date(now)) else {
		return String::new();
	};
	let passed = today_is.since(then).map_or(0, |span| span.get_days());
	match passed {
		..=0 => today(cx).into(),
		1 => common::yesterday(cx).into(),
		2..=3 => {
			const ENGLISH: [&str; 7] = [
				"Monday",
				"Tuesday",
				"Wednesday",
				"Thursday",
				"Friday",
				"Saturday",
				"Sunday",
			];
			const SPANISH: [&str; 7] = [
				"lunes",
				"martes",
				"miércoles",
				"jueves",
				"viernes",
				"sábado",
				"domingo",
			];
			let day = then.weekday().to_monday_zero_offset() as usize;
			match language(cx) {
				Language::English => ENGLISH[day].into(),
				Language::Spanish => SPANISH[day].into(),
			}
		}
		_ => common::on(at, cx),
	}
}
