use std::time::SystemTime;

use astreo_engine::{
	BotShape, ProjectId, World,
	bots::{Day, Days, Deed, Hour, Measure, Morning, Power, Schedule},
};
use gpui::App;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use super::{Language, language, texts};

texts! {
	bots = "Bots" / "Bots";
	back = "Projects" / "Proyectos";
	back_waiting[count] = "Back to the projects: 1 task is your turn" | "Back to the projects: {count} tasks are your turn" / "Volver a los proyectos: te toca 1 tarea" | "Volver a los proyectos: te tocan {count} tareas";
	new_bot = "New bot" / "Nuevo bot";
	search = "Search for a bot" / "Buscar un bot";
	stop_searching = "Stop searching" / "Dejar de buscar";
	none_found = "No bot is called that" / "Ningún bot se llama así";
	agents = "Agents" / "Agentes";
	market = "Marketplace" / "Marketplace";
	pinned = "Pinned" / "Fijados";
	others = "The others" / "Los demás";
	pin = "Pin to the sidebar" / "Fijar en la barra";
	unpin = "Take out of the sidebar" / "Quitar de la barra";
	unread = "Not read" / "Sin leer";

	today = "Today" / "Hoy";
	tomorrow = "Tomorrow" / "Mañana";
	next = "Coming up" / "Lo próximo";
	needs_answer = "A question" / "Una pregunta";
	needs_plan = "Approve the plan" / "Aprobar el plan";
	needs_review = "Review it" / "Revisarla";
	open_bot = "See it" / "Verlo";
	every_minutes[count] = "every minute" | "every {count} minutes" / "cada minuto" | "cada {count} minutos";
	in_hours_and_minutes(hours: u64, minutes: u64) = "in {hours} h {minutes} min" / "en {hours} h {minutes} min";
	in_hours(hours: u64) = "in {hours} h" / "en {hours} h";
	in_minutes(minutes: u64) = "in {minutes} min" / "en {minutes} min";
	do_now(job: &str) = "Do it now: {job}" / "Hacerlo ahora: {job}";
	skip(job: &str) = "Skip this time: {job}" / "Saltar esta vez: {job}";

	what_do_you_want = "What should happen without asking?" / "¿Qué quieres que pase sin pedirlo?";
	watch_name = "Lookout" / "Vigía";
	watch_says = "Tell me if the website stops working" / "Avísame si la web deja de funcionar";
	compass_name = "Compass" / "Brújula";
	compass_says = "Watch the flights and tell me when they drop" / "Mira los vuelos y dime cuándo bajan";
	teller_name = "Chronicler" / "Cronista";
	teller_says = "Every Friday, tell me what has changed" / "Cada viernes, cuéntame lo que ha cambiado";
	scout_name = "Scout" / "Ojeador";
	scout_says = "Find me something to fix in other people's projects" / "Búscame algo que arreglar en proyectos de otros";
	quoted(words: &str) = "“{words}”" / "«{words}»";
	other = "Another" / "Otro";
	other_says = "Whatever you say" / "Lo que tú digas";

	helper_name = "Helper" / "Ayudante";
	helper_purpose = "Whatever you ask, in any project" / "Lo que le pidas, en cualquier proyecto";
	helper_hello = "Where do we start?" / "¿Por dónde empezamos?";
	morning_name = "Tell you what waits for you" / "Contarte lo que te espera";
	morning_what = "I tell you what waits for you: questions, plans and pull requests." / "Te cuento lo que te espera: preguntas, planes y pull requests.";
	morning_one = "1 thing waits for you today" / "Hoy te espera 1 cosa";
	morning_many(count: &str) = "{count} things wait for you today" / "Hoy te esperan {count} cosas";
	evening_name = "Tell you what is left" / "Contarte lo que ha quedado";
	evening_what = "I tell you what is still waiting for you at the end of the day." / "Te cuento lo que sigue esperándote al acabar el día.";
	evening_one = "1 thing is left for you" / "Te ha quedado 1 cosa";
	evening_many(count: &str) = "{count} things are left for you" / "Te han quedado {count} cosas";
	new_bot_hello = "Hello. What do I take care of?" / "Hola. ¿De qué me encargo?";
}

texts! {
	talk_with(bot: &str) = "Conversation with {bot}" / "Conversación con {bot}";
	write_to(bot: &str) = "Write to {bot}" / "Escribe a {bot}";
	show_panel = "Show the panel" / "Enseñar el panel";
	hide_panel = "Hide the panel" / "Esconder el panel";
	more = "More" / "Más";
	pause_bot = "Pause" / "Pausar";
	wake_bot = "Wake it up" / "Despertar";
	remove_bot = "Remove the bot" / "Quitar el bot";
	remove_sure = "Remove it with all it knows" / "Quitarlo con todo lo que sabe";
	keep_it = "Keep it" / "Dejarlo como está";
	change_face = "Change its name or face" / "Cambiar nombre o cara";
	send = "Send" / "Enviar";
	stop = "Stop" / "Parar";
	thinking = "Thinking" / "Pensando";

	steps[count] = "1 step" | "{count} steps" / "1 paso" | "{count} pasos";
	asked(asks: &str, answers: &str) = "{asks} asked {answers}" / "{asks} preguntó a {answers}";
	messages[count] = "1 message" | "{count} messages" / "1 mensaje" | "{count} mensajes";
	new_finding = "new" / "nuevo";
	task_done = "Done" / "Terminada";
	open_task = "Open the task" / "Abrir la tarea";
	open_link = "Open" / "Abrir";
	new_job = "New task" / "Tarea nueva";
	remembers = "Remembers" / "Recuerda";
	tonight = "last night" / "esta noche";
	not_finished = "It could not finish" / "No ha podido terminar";
	per_day = "How many it can open in a day" / "Las que puede abrir en un día";
	any_number = "Any" / "Las que quiera";
	thinks_with = "What it thinks with" / "Con qué piensa";
	waits_its_turn = "Waiting for another bot to finish" / "Espera a que acabe otro bot";
	reads(project: &str) = "Read {project}" / "Leer {project}";
	runs(project: &str) = "Run commands in {project}" / "Ejecutar órdenes en {project}";
	opens_tasks(project: &str) = "Open tasks in {project}" / "Abrir tareas en {project}";
	browses(host: &str) = "Look at the pages of {host}" / "Mirar las páginas de {host}";
	uses(tool: &str) = "Use {tool}" / "Usar {tool}";
	reads_all = "Read all the projects" / "Leer todos los proyectos";
	runs_anywhere = "Run commands in any project" / "Ejecutar órdenes en cualquier proyecto";
	opens_tasks_anywhere = "Open tasks in any project" / "Abrir tareas en cualquier proyecto";
	browses_anywhere = "Look at any page" / "Mirar cualquier página";
	because = "Reason" / "Motivo";
	says_why = "Astreo can't check this. It tells you the reason each time" / "Esto no lo comprueba Astreo. Te dice el motivo cada vez";
	adds_project(path: &str) = "Add the project {path}" / "Añadir el proyecto {path}";
	gone_project = "a project that is gone" / "un proyecto que ya no está";
	give_yes = "Yes, do it" / "Sí, hazlo tú";
	give_no = "Keep asking" / "Sigue preguntando";

	live = "Live" / "En directo";
	take_control = "Take control" / "Tomar el control";
	give_control = "Give control back" / "Devolver el control";
	open_beside = "Open beside" / "Abrir al lado";
	bring_to_chat = "Bring to the chat" / "Traer al chat";
	go_back = "Back" / "Atrás";
	go_forward = "Forward" / "Adelante";
	reload = "Load again" / "Volver a cargar";
}

texts! {
	panel_tabs = "What the panel shows" / "Qué enseña el panel";
	jobs = "Tasks" / "Tareas";
	browser = "Browser" / "Navegador";
	terminal = "Terminal" / "Terminal";
	profile = "Profile" / "Ficha";

	change_bot = "Change its name, face or what it is for" / "Cambiar nombre, cara o para qué está";
	can = "Can" / "Puede";
	since = "since" / "desde";
	times_a_day[count] = "1 a day" | "{count} a day" / "1 al día" | "{count} al día";
	asks_first = "It asks you first" / "Te pregunta antes";
	change_what_it_may = "Change what it can do" / "Cambiar lo que puede";
	ask_each_time = "Ask each time" / "Preguntar cada vez";
	never = "Never" / "Nunca";
	never_in(project: &str) = "Never in {project}" / "Nunca en {project}";
	not_its_thing = "Not its thing" / "No es lo suyo";
	correct = "Correct" / "Corregir";
	forget = "Forget" / "Olvidar";
	done_correcting = "Done" / "Hecho";
	has_talked_with = "Has talked with" / "Ha hablado con";
	knows_nothing = "Nothing yet" / "Nada todavía";
}

texts! {
	jobs_of(bot: &str) = "Tasks of {bot}" / "Tareas de {bot}";
	give_it_a_task = "Give it a task" / "Darle una tarea";
	add = "Add" / "Añadir";
	what_to_do = "What should it do?" / "¿Qué tiene que hacer?";
	when = "When" / "Cuándo";
	shows_it_in = "Shows it in" / "La enseña en";
	how_it_shows = "How it shows the result" / "Cómo enseña el resultado";
	tells_me = "Tells me" / "Me avisa";
	view_chart = "Chart" / "Gráfica";
	view_card = "Card" / "Tarjeta";
	view_sentence = "Sentence" / "Frase";
	tells_always = "Always" / "Siempre";
	tells_failing = "Only if it fails" / "Solo si falla";
	tells_over(limit: &str) = "If it goes over {limit}" / "Si pasa de {limit}";
	last_times = "Last times" / "Últimas veces";
	do_job_now = "Do it now" / "Hacerla ahora";
	remove = "Remove" / "Quitar";
	remove_job_sure = "Yes, remove it" / "Sí, quitarla";
	failed = "Failed" / "Falló";
	done = "Done" / "Hecha";

	on_demand = "Only when you ask" / "Solo cuando se lo pides";
	each_minutes[count] = "Every minute" | "Every {count} minutes" / "Cada minuto" | "Cada {count} minutos";
	each_hours[count] = "Every hour" | "Every {count} hours" / "Cada hora" | "Cada {count} horas";
	each_day(time: &str) = "Every day at {time}" / "Cada día a las {time}";
	each_day_at_one(time: &str) = "Every day at {time}" / "Cada día a la {time}";
	each_night(time: &str) = "Every night at {time}" / "Cada noche a las {time}";
	each_night_at_one(time: &str) = "Every night at {time}" / "Cada noche a la {time}";
	every_day = "Every day" / "Cada día";
	every_weekday = "Monday to Friday" / "De lunes a viernes";
	every_weekend = "On weekends" / "Los fines de semana";
	every(day: &str) = "Every {day}" / "Cada {day}";
	days_a_week(count: usize) = "{count} days a week" / "{count} días a la semana";
	both(first: &str, last: &str) = "{first} and {last}" / "{first} y {last}";
	on_weekdays(time: &str) = "Monday to Friday at {time}" / "De lunes a viernes a las {time}";
	on_a_day(day: &str, time: &str) = "{day}, {time}" / "{day}, {time}";

	its_face = "Its face and its name" / "Su cara y su nombre";
	change_name = "Change the name" / "Cambiar el nombre";
	name = "Name" / "Nombre";
	what_for = "What it is for" / "Para qué está";
	color = "Colour" / "Color";
	shape = "Shape" / "Forma";
}

/// What a bot is let to do. These words are ours, as those of a bot can say something else.
pub fn power(power: &Power, world: &World, cx: &App) -> String {
	let name = |project: ProjectId| match world.project(project) {
		Some(project) => project.name.clone(),
		None => gone_project(cx).to_owned(),
	};
	match power {
		Power::Read { project } => reads(&name(*project), cx),
		Power::Run { project } => runs(&name(*project), cx),
		Power::OpenTasks { project } => opens_tasks(&name(*project), cx),
		Power::Browse { host } => browses(host, cx),
		Power::Tool { name } => uses(name, cx),
		Power::AddProject { path } => adds_project(&path.to_string_lossy(), cx),
		Power::BringProject { project, fork } => super::adding::brings(project, fork, cx),
		Power::Everywhere { deed } => match deed {
			Deed::Read => reads_all(cx),
			Deed::Run => runs_anywhere(cx),
			Deed::OpenTasks => opens_tasks_anywhere(cx),
			Deed::Browse => browses_anywhere(cx),
		}
		.to_owned(),
		Power::UploadProject { project, to, .. } => {
			super::upload::uploads(&name(*project), &to.owner, &to.name, cx)
		}
	}
}

/// Its name as people say it, for who can't see the drawing.
pub fn shape_name(shape: BotShape, cx: &App) -> &'static str {
	let (english, spanish) = match shape {
		BotShape::Ball => ("Ball", "Bola"),
		BotShape::Hexagon => ("Hexagon", "Hexágono"),
		BotShape::Drop => ("Drop", "Gota"),
		BotShape::Cloud => ("Cloud", "Nube"),
		BotShape::Capsule => ("Pill", "Píldora"),
		BotShape::Peak => ("Triangle", "Triángulo"),
		BotShape::Box => ("Square", "Cuadrado"),
		BotShape::Egg => ("Egg", "Huevo"),
	};
	match language(cx) {
		Language::English => english,
		Language::Spanish => spanish,
	}
}

pub fn color_name(index: usize, cx: &App) -> &'static str {
	const ENGLISH: [&str; 8] = [
		"Light", "Pink", "Orange", "Ochre", "Green", "Blue", "Purple", "Grey",
	];
	const SPANISH: [&str; 8] = [
		"Claro", "Rosa", "Naranja", "Ocre", "Verde", "Azul", "Morado", "Gris",
	];
	match language(cx) {
		Language::English => ENGLISH[index],
		Language::Spanish => SPANISH[index],
	}
}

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

fn in_language<const N: usize>(
	names: &[[&'static str; N]; 2],
	index: usize,
	cx: &App,
) -> &'static str {
	names[usize::from(language(cx) == Language::Spanish)][index]
}

fn local(time: SystemTime) -> Option<ZonedDateTime> {
	let time = Timestamp::try_from(time).ok()?;
	Some(time.to_zoned_datetime(TimeZone::system()))
}

fn capital(text: &str) -> String {
	let mut letters = text.chars();
	letters
		.next()
		.map(|first| first.to_uppercase().chain(letters).collect())
		.unwrap_or_default()
}

fn weekday(at: &ZonedDateTime, cx: &App) -> &'static str {
	in_language(&DAYS, at.weekday().to_monday_zero_offset() as usize, cx)
}

fn day_and_month(at: &ZonedDateTime, cx: &App) -> String {
	let month = in_language(&MONTHS, at.month() as usize - 1, cx);
	match language(cx) {
		Language::English => format!("{month} {}", at.day()),
		Language::Spanish => format!("{} de {month}", at.day()),
	}
}

/// «jueves, 31 de diciembre».
pub fn date(at: SystemTime, cx: &App) -> String {
	local(at).map_or_else(String::new, |at| {
		format!("{}, {}", weekday(&at, cx), day_and_month(&at, cx))
	})
}

/// «18 dic».
pub fn short_date(at: SystemTime, cx: &App) -> String {
	local(at).map_or_else(String::new, |at| short_day(&at, cx))
}

fn short_day(at: &ZonedDateTime, cx: &App) -> String {
	let month: String = in_language(&MONTHS, at.month() as usize - 1, cx)
		.chars()
		.take(3)
		.collect();
	match language(cx) {
		Language::English => format!("{month} {}", at.day()),
		Language::Spanish => format!("{} {month}", at.day()),
	}
}

/// «9:47».
pub fn clock(at: SystemTime) -> String {
	local(at).map_or_else(String::new, |at| {
		format!("{}:{:02}", at.hour(), at.minute())
	})
}

/// How many days from the one of `now` to the one of `at`.
pub fn days_between(now: SystemTime, at: SystemTime) -> i32 {
	let (Some(now), Some(at)) = (local(now), local(at)) else {
		return 0;
	};
	now.date()
		.until(at.date())
		.map_or(0, |passed| passed.get_days())
}

/// When a bot said something: «ahora», «3 min», «9:00», «ayer».
pub fn said_at(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let minutes = now.duration_since(at).unwrap_or_default().as_secs() / 60;
	if (30..60).contains(&minutes) && days_between(now, at) == 0 {
		return clock(at);
	}
	super::common::ago(at, now, cx)
}

/// When two bots talked: «9:21» today, and the day before that.
pub fn talked_at(at: SystemTime, now: SystemTime, cx: &App) -> String {
	match days_between(now, at) {
		0 => clock(at),
		-1 => super::common::yesterday(cx).to_owned(),
		_ => short_date(at, cx),
	}
}

/// The day something is, as a heading: «Hoy», «Mañana», «Viernes», «18 dic».
pub fn coming_day(at: SystemTime, now: SystemTime, cx: &App) -> String {
	match (days_between(now, at), local(at)) {
		(0, _) => today(cx).to_owned(),
		(1, _) => tomorrow(cx).to_owned(),
		(2..=6, Some(at)) => capital(weekday(&at, cx)),
		(_, Some(at)) => short_day(&at, cx),
		(_, None) => String::new(),
	}
}

/// When something was said, or done: «Hoy, 8:02», «Ayer, 8:05», «Lunes, 21:40», «29 dic, 3:00».
/// `names` says whether the days of the week have their name.
pub fn day_and_time(at: SystemTime, now: SystemTime, names: bool, cx: &App) -> String {
	let Some(then) = local(at) else {
		return String::new();
	};
	let day = match days_between(now, at) {
		0 => today(cx).to_owned(),
		-1 => capital(super::common::yesterday(cx)),
		-6..=-2 if names => capital(weekday(&then, cx)),
		_ => short_day(&then, cx),
	};
	format!("{day}, {}:{:02}", then.hour(), then.minute())
}

fn hour(at: Hour) -> String {
	format!("{}:{:02}", at.hour, at.minute)
}

/// Whether something happened in the night that ends today.
pub fn was_tonight(at: SystemTime, now: SystemTime) -> bool {
	days_between(now, at) == 0 && local(at).is_some_and(|at| at.hour() < 6)
}

/// «Cada noche a las 3:00».
pub fn schedule(schedule: Schedule, cx: &App) -> String {
	match schedule {
		Schedule::OnDemand => on_demand(cx).to_owned(),
		Schedule::Every { minutes } if minutes >= 60 && minutes % 60 == 0 => {
			each_hours(minutes as usize / 60, cx)
		}
		Schedule::Every { minutes } => each_minutes(minutes as usize, cx),
		Schedule::Daily { at } => {
			let night = at.hour >= 21 || at.hour < 6;
			let one = at.hour == 1;
			let say = match (night, one) {
				(true, true) => each_night_at_one,
				(true, false) => each_night,
				(false, true) => each_day_at_one,
				(false, false) => each_day,
			};
			say(&hour(at), cx)
		}
		Schedule::Weekdays { at } => on_weekdays(&hour(at), cx),
		Schedule::Weekly { day, at } => on_a_day(&day_name(day, cx), &hour(at), cx),
		Schedule::Days { days, at } => on_a_day(&which_days(days, cx), &hour(at), cx),
	}
}

/// Some days of each week, as people say them.
pub fn which_days(days: Days, cx: &App) -> String {
	let days: Vec<_> = days.iter().collect();
	let name = |day: &Day| in_language(&DAYS, *day as usize, cx);
	match &days[..] {
		[] => on_demand(cx).to_owned(),
		[day] => every(name(day), cx),
		all if *all == Day::ALL => every_day(cx).to_owned(),
		all if *all == Day::ALL[..5] => every_weekday(cx).to_owned(),
		all if *all == Day::ALL[5..] => every_weekend(cx).to_owned(),
		[first @ .., last] if first.len() < 3 => {
			let first: Vec<_> = first.iter().map(name).collect();
			capital(&both(&first.join(", "), name(last), cx))
		}
		all => days_a_week(all.len(), cx),
	}
}

/// How a calendar names it.
pub fn day_letter(day: Day, cx: &App) -> &'static str {
	const LETTERS: [[&str; 7]; 2] = [
		["M", "T", "W", "T", "F", "S", "S"],
		["L", "M", "X", "J", "V", "S", "D"],
	];
	in_language(&LETTERS, day as usize, cx)
}

pub fn day_name(day: Day, cx: &App) -> String {
	capital(in_language(&DAYS, day as usize, cx))
}

/// How long is left: «en 4 h 20 min».
pub fn time_left(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let minutes = at
		.duration_since(now)
		.unwrap_or_default()
		.as_secs()
		.div_ceil(60);
	match (minutes / 60, minutes % 60) {
		(0, minutes) => in_minutes(minutes.max(1), cx),
		(hours, 0) => in_hours(hours, cx),
		(hours, minutes) => in_hours_and_minutes(hours, minutes, cx),
	}
}

/// How long some steps took: «14 s», «1 min 12 s».
pub fn took(seconds: f32, cx: &App) -> String {
	let seconds = seconds.round().max(1.) as u64;
	match (seconds / 60, seconds % 60) {
		(minutes @ 1..60, seconds @ 1..) => format!("{minutes} min {seconds} s"),
		_ => super::common::lasted(seconds, cx),
	}
}

/// «1,8 s», «62 €», «3 s».
pub fn measure(measure: &Measure, cx: &App) -> String {
	number(measure, measure.amount.fract() != 0., cx)
}

/// The same with a decimal always, for what stands beside others that have one.
pub fn exact(measure: &Measure, cx: &App) -> String {
	number(measure, true, cx)
}

fn number(measure: &Measure, decimal: bool, cx: &App) -> String {
	let number = if decimal {
		format!("{:.1}", measure.amount)
	} else {
		format!("{:.0}", measure.amount)
	};
	let number = match language(cx) {
		Language::English => number,
		Language::Spanish => number.replace('.', ","),
	};
	format!("{number} {}", measure.unit).trim_end().to_owned()
}

/// A bar of a chart, for who can't see it: «18 de diciembre: 2,1 s».
pub fn point(at: SystemTime, value: &Measure, cx: &App) -> String {
	let day = local(at).map_or_else(String::new, |at| day_and_month(&at, cx));
	format!("{day}: {}", exact(value, cx))
}

/// The jobs that Ayudante comes with, which the engine does without thinking.
pub fn mornings(cx: &App) -> Vec<Morning> {
	let job = |name: &str, what: &str, at, one: &str, many: String| Morning {
		name: name.into(),
		what: what.into(),
		at: Hour::new(at, 0),
		one: one.into(),
		many,
	};
	vec![
		job(
			morning_name(cx),
			morning_what(cx),
			9,
			morning_one(cx),
			morning_many("{n}", cx),
		),
		job(
			evening_name(cx),
			evening_what(cx),
			20,
			evening_one(cx),
			evening_many("{n}", cx),
		),
	]
}
