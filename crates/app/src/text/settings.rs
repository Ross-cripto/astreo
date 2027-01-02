use astreo_engine::Device;
use gpui::App;
use jiff::{Timestamp, tz::TimeZone};

use super::{Language, common, language, texts};

texts! {
	settings = "Settings" / "Ajustes";
	find = "Find a setting" / "Buscar un ajuste";
	none_found = "Nothing with that name" / "Nada con ese nombre";
	close = "Close the settings" / "Cerrar los ajustes";

	general = "General" / "General";
	look = "Appearance" / "Aspecto";
	notices = "Notices" / "Avisos";
	keys = "Shortcuts" / "Atajos";
	usage = "Usage" / "Uso";
	harness = "Harness" / "Harness";
	permissions = "Permissions" / "Permisos";
	limits = "Limits" / "Límites";
	memory = "Memory" / "Memoria";
	secrets = "Keys" / "Claves";
	computer = "This computer" / "Este equipo";
	devices = "Devices" / "Dispositivos";
	agents_group = "Agents" / "Agentes";
	two(one: &str, other: &str) = "{one} and {other}" / "{one} y {other}";
	computer_and_devices = "Computer and devices" / "Equipo y dispositivos";
}

texts! {
	accounts = "Accounts" / "Cuentas";
	add_account = "Add an account" / "Añadir una cuenta";
	sign_out(name: &str) = "Sign out of {name}" / "Salir de {name}";
	finish_in_browser = "Finish in the browser" / "Termina en el navegador";
	copy_code = "Copy it and open GitHub" / "Copiarlo y abrir GitHub";
	cancel = "Cancel" / "Cancelar";
	install = "Install" / "Instalar";

	who_does_what = "Who does what" / "Quién hace qué";
	plans = "Plan" / "Planear";
	writes = "Write" / "Programar";
	reviews = "Review" / "Revisar";
	bots = "Bots" / "Bots";
	effort_of(role: &str) = "{role}: effort" / "{role}: esfuerzo";
	low = "Low" / "Bajo";
	medium = "Medium" / "Medio";
	high = "High" / "Alto";
	very_high = "Very high" / "Muy alto";
	most = "Most" / "Máximo";

	when_it_opens = "When it opens" / "Al abrir";
	where_you_were = "Where you were" / "Donde lo dejaste";
	home = "Home" / "Inicio";
	send_with = "Send with" / "Enviar con";
	close_after = "Close the task after the PR" / "Cerrar la tarea tras el PR";
	days[count] = "1 day" | "{count} days" / "1 día" | "{count} días";
	language_ = "Language" / "Idioma";
	less = "Less" / "Menos";
	more = "More" / "Más";
}

texts! {
	theme = "Theme" / "Tema";
	like_the_system = "Like the system" / "Como el sistema";
	light = "Light" / "Claro";
	dark = "Dark" / "Oscuro";
	background = "Background" / "Fondo";
	see_all = "See all" / "Ver todos";
	no_background = "None" / "Ninguno";
	own_photo = "Your photo" / "Tu foto";
	letters = "Text" / "Letra";
	text = "Text" / "Texto";
	text_size = "Text size" / "Tamaño del texto";
	code = "Code" / "Código";
	code_font = "Code font" / "Letra del código";
	code_size = "Code size" / "Tamaño del código";
	movement = "Movement" / "Movimiento";
	animations = "Animations" / "Animaciones";
	always = "Always" / "Siempre";
	never = "Never" / "Nunca";
}

texts! {
	when = "When" / "Cuándo";
	mac = "Mac" / "Mac";
	pc = "PC" / "PC";
	phone = "Phone" / "Móvil";
	question = "You are asked a question" / "Te hacen una pregunta";
	plan = "A plan waits for your yes" / "Un plan espera tu sí";
	ready = "A task is ready" / "Una tarea está lista";
	stuck = "A task gets stuck" / "Una tarea se atasca";
	bot = "A bot writes to you" / "Te escribe un bot";
	limit = "You are close to a limit" / "Te acercas a un límite";
	notice_in(notice: &str, place: &str) = "{notice}, on the {place}" / "{notice}, en el {place}";
	silence = "Silence" / "Silencio";
	at_night = "At night" / "De noche";
	to = "to" / "a";
	from_hour = "From" / "Desde";
	to_hour = "To" / "Hasta";
	sound = "Sound" / "Sonido";
}

texts! {
	everywhere = "Everywhere" / "En todas partes";
	new_task = "New task" / "Nueva tarea";
	search = "Search" / "Buscar";
	hide_sidebar = "Hide the sidebar" / "Esconder la barra";
	writing = "While writing" / "Al escribir";
	send = "Send" / "Enviar";
	new_line = "New line" / "Otra línea";
	bring = "Bring something" / "Traer algo";
	stop_agent = "Stop the agent" / "Parar al agente";
	the_panel = "The panel" / "El panel";
	hide_panel = "Hide the panel" / "Esconder el panel";
	changes = "Changes" / "Cambios";
	audit = "Audit" / "Auditoría";
	preview = "Preview" / "Vista previa";
	terminal = "Terminal" / "Terminal";
	reading = "Reading the changes" / "Leer los cambios";
	next_file = "Next file" / "Archivo siguiente";
	previous_file = "Previous file" / "Archivo anterior";
	read = "Read" / "Leído";
	send_comments = "Send comments" / "Enviar comentarios";
	change_keys(name: &str, keys: &str) = "{name}: {keys}. Change" / "{name}: {keys}. Cambiar";
	as_they_came = "As they came" / "Dejarlos como venían";
	press_keys = "Press the keys" / "Pulsa las teclas";
	keys_of(name: &str) = "{name} has them" / "Las tiene {name}";
	keys_taken = "They already do something" / "Ya hacen otra cosa";
	add_key(key: &str) = "Add {key}" / "Añade {key}";
}

texts! {
	when_it_keeps = "When it keeps" / "Cuándo guarda";
	keeps_alone = "By itself" / "Guarda solo";
	asks_me = "Asks me" / "Me pregunta";
	never_keeps = "Never" / "No guarda";
	whose = "Whose" / "De quién";
	you = "You" / "Tú";
	whats_new = "New" / "Nuevo";
	and_more[count] = "1 more" | "{count} more" / "1 más" | "{count} más";
	discard = "Discard" / "Descartar";
	keep_it = "Keep" / "Guardar";
	undo = "Undo" / "Deshacer";
	said_before(text: &str) = "before: {text}" / "antes: {text}";
	was_and_is(before: &str, after: &str) = "Before: {before}. Now: {after}" / "Antes: {before}. Ahora: {after}";
	remembers = "Remembers" / "Recuerda";
	letters_of(used: &str, total: &str) = "{used} of {total} letters" / "{used} de {total} letras";
	share(part: u32) = "{part}%" / "{part} %";
	nothing_yet = "Nothing yet" / "Nada todavía";
	memory_line = "Memory" / "Recuerdo";
	forgotten(text: &str) = "Forgotten: {text}" / "Olvidado: {text}";
	to_conversation = "Go to the conversation" / "Ir a la conversación";
	not_there = "it is not there any more" / "ya no está";
	some_bot = "A bot" / "Un bot";
	some_task = "A task" / "Una tarea";
	forget = "Forget" / "Olvidar";
	tell_it = "Tell it something to remember" / "Cuéntale algo que deba recordar";
	known_already = "It already remembers it" / "Ya lo recuerda";
	too_long[count] = "No room: 1 letter too many" | "No room: {count} letters too many" / "No cabe: sobra 1 letra" | "No cabe: sobran {count} letras";
	like_a_key = "It looks like a key" / "Parece una clave";
}

texts! {
	restart = "Restart Astreo" / "Reiniciar Astreo";
	stop_and_restart[count] = "Stop 1 task and restart" | "Stop {count} tasks and restart" / "Parar 1 tarea y reiniciar" | "Parar {count} tareas y reiniciar";
	processor = "Processor" / "Procesador";
	disk = "Disk" / "Disco";
	of(used: &str, total: &str) = "{used} of {total}" / "{used} de {total}";
	installed = "Installed" / "Instalado";
	needs(version: &str) = "Needs {version}" / "Necesita la {version}";
	does_not_answer = "Does not answer" / "No responde";
	update_alone = "Update by themselves" / "Actualizarse solos";
	copies = "Copies of tasks" / "Copias de tareas";
	open_ones = "Open" / "Abiertas";
	closed_ones = "Closed" / "Cerradas";
	delete = "Delete" / "Borrar";
	delete_closed = "Delete them, and what git ignores in them, like .env" / "Borrarlas, y lo que git ignora en ellas, como .env";
	deleting = "Deleting" / "Borrando";
	power = "Power" / "Encendido";
	start_with_computer = "Start with the computer" / "Arrancar con el equipo";
	keep_awake = "Don't sleep while they work" / "Que no se duerma mientras trabajan";

	connected = "Connected" / "Conectado";
	minutes_ago(count: u64) = "{count} min ago" / "hace {count} min";
	hours_ago(count: u64) = "{count} h ago" / "hace {count} h";
	its_agents = "Its agents" / "Sus agentes";
	since(day: &str) = "Since {day}" / "Desde el {day}";
	remove = "Remove" / "Quitar";
	remove_device(name: &str) = "Remove {name}" / "Quitar {name}";
	add = "Add" / "Añadir";
}

texts! {
	all_projects = "All projects" / "Todos los proyectos";
	for_all = "It holds in all your projects." / "Vale para todos tus proyectos.";
	each_can_change = "Each one can change it in its own." / "Cada uno puede cambiarlo en los suyos.";
	asks_for_the_plan = "You approve the plan if it touches" / "Te pide aprobar el plan si toca";
	the_rest_starts = "The rest starts by itself" / "Lo demás lo empieza solo";
	stored_data = "Stored data" / "Datos guardados";
	stored_data_is = "Delete it, move it or change its shape" / "Borrar, mover o cambiar su forma";
	payments = "Payments" / "Pagos";
	access = "Sign-in and keys" / "Accesos y claves";
	new_library = "A new library" / "Una librería nueva";
	many_files = "Many files, from" / "Muchos archivos, a partir de";
	how_many_files = "Number of files" / "Número de archivos";
	stop_at_many = "Stop if it changes many files" / "Parar si cambia muchos archivos";
	without_asking = "It can do without asking you" / "Puede hacer sin preguntarte";
	open_pull = "Open the PR" / "Abrir el PR";
	merging_is_yours = "Merging it is always up to you" / "Mezclarlo es siempre cosa tuya";
	start_web_of_project = "Start the web of the project" / "Poner en marcha la web del proyecto";
	start_web = "Start the web" / "Poner en marcha la web";
	search_web = "Search the internet" / "Buscar en internet";
}

texts! {
	in_all = "In all of them" / "En todos";
	each_project = "Each project" / "Cada proyecto";
	more_rules(count: usize) = "{count} more" / "{count} más";
	cannot_read = "It can't be read" / "No se puede leer";
	nowhere = "Write what you don't want to happen in any" / "Escribe qué no quieres que pase en ninguno";
	write_to(name: &str) = "Write to {name}" / "Escribe a {name}";
	about_all(what: &str) = "For the harness of all my projects: {what}" / "Para el harness de todos mis proyectos: {what}";
}

/// A number with at most one decimal: «12,5».
pub fn number(value: f32, cx: &App) -> String {
	let text = format!("{value:.1}");
	let text = text.strip_suffix(".0").unwrap_or(&text);
	match language(cx) {
		Language::English => text.to_owned(),
		Language::Spanish => text.replace('.', ","),
	}
}

/// How many bytes one of the units has of the one before. Memory is told by 1024 and disks by 1000,
/// as the system and who sells them do.
#[derive(Clone, Copy)]
pub enum Counted {
	Memory,
	Disk,
}

/// «21 GB», with a decimal only under ten.
pub fn bytes(count: u64, by: Counted, cx: &App) -> String {
	let (value, unit) = scaled(count, by);
	format!("{} {unit}", rounded(value, cx))
}

/// «18 de 32 GB», or with both units when they are not the same: «412 GB de 1 TB».
pub fn part_of(used: u64, total: u64, by: Counted, cx: &App) -> String {
	let ((value, unit), (_, total_unit)) = (scaled(used, by), scaled(total, by));
	let used = if unit == total_unit {
		rounded(value, cx)
	} else {
		bytes(used, by, cx)
	};
	of(&used, &bytes(total, by, cx), cx)
}

fn rounded(value: f64, cx: &App) -> String {
	if value < 9.95 {
		number(value as f32, cx)
	} else {
		format!("{value:.0}")
	}
}

fn scaled(count: u64, by: Counted) -> (f64, &'static str) {
	const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
	let step = match by {
		Counted::Memory => 1024.,
		Counted::Disk => 1000.,
	};
	let mut value = count as f64;
	let mut unit = 0;
	while value >= 999.5 && unit + 1 < UNITS.len() {
		value /= step;
		unit += 1;
	}
	(value, UNITS[unit])
}

/// When a machine was last here. There is none while it is connected.
pub fn last_seen(device: &Device, now: std::time::SystemTime, cx: &App) -> Option<String> {
	let at = device.last_seen?;
	let seconds = now.duration_since(at).unwrap_or_default().as_secs();
	Some(match seconds {
		0..60 => common::now(cx).into(),
		60..3600 => minutes_ago(seconds / 60, cx),
		3600..86400 => hours_ago(seconds / 3600, cx),
		_ => common::ago(at, now, cx),
	})
}

/// «Desde el 30 dic».
pub fn since_day(at: std::time::SystemTime, cx: &App) -> String {
	let day = Timestamp::try_from(at)
		.map(|at| common::day(&at.to_zoned_datetime(TimeZone::system()), cx))
		.unwrap_or_default();
	since(&day, cx)
}
