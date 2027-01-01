//! The words to look for something, and to bring it into a message.

use std::time::SystemTime;

use gpui::App;
use jiff::{Timestamp, tz::TimeZone};

use super::{Language, common, language, texts};
use crate::SettingsPage;

texts! {
	search_everything = "Search everything" / "Buscar en todo";
	placeholder = "Search" / "Buscar";
	escape = "esc" / "esc";
	recent = "Recent" / "Reciente";
	projects = "Projects" / "Proyectos";
	tasks = "Tasks" / "Tareas";
	files = "Files" / "Archivos";
	bots = "Bots" / "Bots";
	settings = "Settings" / "Ajustes";
	orders = "Actions" / "Órdenes";
	more[count] = "1 more" | "{count} more" / "1 más" | "{count} más";
	nothing(query: &str) = "Nothing with “{query}”" / "Nada con «{query}»";
	new_task = "New task" / "Nueva tarea";
	your_turn(count: usize) = "{count} for you" / "{count} te toca";
	working(count: usize) = "{count} working" / "{count} trabajando";

	new_task_in(project: &str) = "New task in {project}" / "Nueva tarea en {project}";
	terminal_in(project: &str) = "Terminal in {project}" / "Terminal en {project}";
	stop_agent = "Stop the agent" / "Parar al agente";
	open_settings = "Open the settings" / "Abrir los ajustes";
	background = "Change the background" / "Cambiar el fondo";
	hide_sidebar = "Hide the sidebar" / "Esconder la barra";
	show_sidebar = "Show the sidebar" / "Enseñar la barra";
	toggle_panel = "Show or hide the panel" / "Enseñar o esconder el panel";
	next_file = "Next file" / "Archivo siguiente";
	previous_file = "Previous file" / "Archivo anterior";
	mark_read = "Mark as read" / "Marcar como leído";
	reopen(task: &str) = "Reopen {task}" / "Volver a abrir {task}";
	quit = "Quit Astreo" / "Salir de Astreo";

	everything = "All" / "Todo";
	agents = "Agents" / "Agentes";
	web = "Web" / "Web";
	change = "switch" / "cambiar";
	of_this_task = "From this task" / "De esta tarea";
	other_tasks = "Other tasks" / "Otras tareas";
	the_changes = "The changes" / "Los cambios";
	changed_files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	the_preview = "What it looks like" / "Lo que se ve";
	of_the_preview = "a picture of the preview" / "una captura de la vista previa";
	the_terminal = "The terminal" / "La terminal";
	of_the_terminal = "the last that came out" / "lo último que salió";
	line_of(file: &str, line: u32) = "{file}, line {line}" / "{file}, línea {line}";
	a_bot = "bot" / "bot";
	an_agent = "agent" / "agente";
	function = "function" / "función";
	type_ = "type" / "tipo";
	task_from(when: &str) = "task, {when}" / "tarea, {when}";
	bring_it = "bring" / "traer";
	choose_lines = "choose some lines" / "elegir unas líneas";
	back = "back" / "volver";
	more_lines = "more lines" / "más líneas";
	lines(first: u32, last: u32) = "{first} to {last}" / "{first} a {last}";
	line(number: u32) = "line {number}" / "línea {number}";
	a_page = "a page" / "una página";
	on_the_web = "on the web" / "en la web";
	write_address = "Write an address or what to look for" / "Escribe una dirección o qué buscar";
	nothing_to_bring = "Nothing" / "Nada";
	picture = "Picture" / "Imagen";
	not_text = "It is not text" / "No es texto";
}

pub fn setting(page: SettingsPage, cx: &App) -> &'static str {
	let (english, spanish) = match page {
		SettingsPage::General => ("General", "General"),
		SettingsPage::Look => ("Appearance", "Aspecto"),
		SettingsPage::Notices => ("Notifications", "Avisos"),
		SettingsPage::Keys => ("Shortcuts", "Atajos"),
		SettingsPage::Usage => ("Usage", "Uso"),
		SettingsPage::Harness => ("Harness", "Harness"),
		SettingsPage::Permissions => ("Permissions", "Permisos"),
		SettingsPage::Limits => ("Limits", "Límites"),
		SettingsPage::Memory => ("Memory", "Memoria"),
		SettingsPage::Secrets => ("Secrets", "Claves"),
		SettingsPage::Computer => ("This computer", "Este PC"),
		SettingsPage::Devices => ("Devices", "Dispositivos"),
	};
	match language(cx) {
		Language::English => english,
		Language::Spanish => spanish,
	}
}

/// What else a page of the settings is looked for by.
pub fn setting_words(page: SettingsPage, cx: &App) -> &'static str {
	let (english, spanish) = match page {
		SettingsPage::General => (
			"accounts model effort language start",
			"cuentas modelo esfuerzo idioma abrir enviar",
		),
		SettingsPage::Look => (
			"theme dark light background font size",
			"tema oscuro claro fondo letra tamaño",
		),
		SettingsPage::Notices => ("alerts sound silence", "notificaciones sonido silencio"),
		SettingsPage::Keys => ("keyboard keys", "teclado teclas"),
		SettingsPage::Usage => ("limits tokens cost", "consumo tokens gasto"),
		SettingsPage::Harness => ("instructions skills rules", "instrucciones skills reglas"),
		SettingsPage::Permissions => ("ask allow commands", "preguntar permitir comandos"),
		SettingsPage::Limits => ("never guardrails", "nunca guardrails"),
		SettingsPage::Memory => ("remember", "recordar"),
		SettingsPage::Secrets => ("keys passwords tokens", "secretos contraseñas tokens"),
		SettingsPage::Computer => (
			"disk processor updates versions",
			"ordenador disco procesador actualizar versiones",
		),
		SettingsPage::Devices => ("phone pair", "móvil enlazar"),
	};
	match language(cx) {
		Language::English => english,
		Language::Spanish => spanish,
	}
}

/// How long ago, with the name of the day for those of this week: «2 min», «ayer», «jueves».
pub fn when(at: SystemTime, now: SystemTime, cx: &App) -> String {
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
	let day = |time: SystemTime| {
		let time = Timestamp::try_from(time).ok()?;
		Some(time.to_zoned_datetime(TimeZone::system()).date())
	};
	if let (Some(then), Some(today)) = (day(at), day(now))
		&& let Ok(2..=6) = today.since(then).map(|passed| passed.get_days())
	{
		let names = match language(cx) {
			Language::English => ENGLISH,
			Language::Spanish => SPANISH,
		};
		return names[then.weekday().to_monday_zero_offset() as usize].to_owned();
	}
	common::ago(at, now, cx)
}

/// How much a file takes: «6 MB».
pub fn size(bytes: u64) -> String {
	match bytes {
		1_000_000_000.. => format!("{} GB", bytes / 1_000_000_000),
		1_000_000.. => format!("{} MB", bytes / 1_000_000),
		1_000.. => format!("{} kB", bytes / 1_000),
		_ => format!("{bytes} B"),
	}
}
