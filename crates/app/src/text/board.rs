use super::texts;

texts! {
	all_tasks = "All tasks" / "Todas las tareas";
	all_projects = "All projects" / "Todos los proyectos";
	board = "Board" / "Tablero";
	list = "List" / "Lista";
	your_turn = "Your turn" / "Te toca";
	working = "Working" / "Trabajando";
	done = "Done" / "Terminadas";
	bot_tasks = "Tasks of the bots" / "Tareas de los bots";
	last_went_well = "The last one went well." / "La última fue bien.";
	last_went_badly = "The last one went wrong." / "La última fue mal.";
	not_done_yet = "Not done yet." / "Todavía no la ha hecho.";
	only_if_bad = "It only tells you if something goes wrong." / "Solo avisa si algo va mal.";
	paused = "Paused" / "En pausa";
	sent = "Sent" / "Enviadas";
	closed = "Closed" / "Cerradas";
	see_all = "See all" / "Ver todas";
	see_less = "See less" / "Ver menos";

	waits_for_place = "Waiting for a place" / "Espera un puesto";
	finished = "Finished." / "Terminado.";
	finished_unchecked[count] = "Finished. 1 thing is left unchecked." | "Finished. {count} things are left unchecked." / "Terminado. Queda 1 cosa sin comprobar." | "Terminado. Quedan {count} cosas sin comprobar.";
	approve_first(reason: &str) = "{reason}: approve the plan before it starts." / "{reason}: aprueba el plan antes de empezar.";
	approve_plan = "Approve the plan before it starts." / "Aprueba el plan antes de empezar.";
	merged = "PR merged" / "PR mezclado";
	pull_request_sent = "PR sent, no answer yet" / "PR enviado, sin respuesta";
	files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	tests[count] = "1 test" | "{count} tests" / "1 prueba" | "{count} pruebas";
	done_of(done: usize, total: usize) = "{done} of {total}" / "{done} de {total}";

	open_pull_request = "Open the PR" / "Abrir el PR";
	read_changes = "Read changes" / "Leer cambios";
	see_plan = "See the plan" / "Ver el plan";

	today_at(time: &str) = "today {time}" / "hoy {time}";
	tomorrow_at(time: &str) = "tomorrow {time}" / "mañana {time}";

	nothing_waits = "Nothing is waiting for you" / "Nada te espera";
	closed_last(when: &str) = "You closed the last one {when}." / "La última la cerraste {when}.";
	new_task = "New task" / "Nueva tarea";
	see_closed = "See the closed ones" / "Ver las cerradas";

	open_tasks[count] = "1 open task" | "{count} open tasks" / "1 tarea abierta" | "{count} tareas abiertas";
	side_by_side = "Side by side" / "Al lado";
	one_at_a_time = "One at a time" / "De una en una";
	more = "More" / "Más";
	take_all_out = "Remove them all" / "Quitarlas todas";
	open_alone = "Open it alone" / "Abrirla sola";
	take_out = "Remove from here" / "Quitar de aquí";
	previous_task = "Previous task" / "Tarea anterior";
	next_task = "Next task" / "Tarea siguiente";
	pick_tasks = "Choose the tasks to see side by side" / "Elige las tareas que quieres ver a la vez";

	write_while_it_works = "Write while it works" / "Escribe mientras trabaja";
	search = "Search" / "Buscar";
	places(places: usize, files: usize) = "{places} places in {files} files" / "{places} sitios en {files} archivos";
	failed(count: usize) = "{count} failed" / "{count} mal";
	passed(count: usize) = "{count} passed" / "{count} bien";
	writing = "writing" / "escribiendo";
	about_files(count: usize) = "about {count} files" / "unos {count} archivos";
	leaves_alone = "It leaves alone" / "No toca";
	approve = "Approve and start" / "Aprobar y empezar";
	ask_change = "Ask for a change" / "Pedir un cambio";
	not_now = "Not now" / "Ahora no";
}

/// The days of the week, Monday first: whole and short.
pub fn weekday(day: usize, short: bool, cx: &gpui::App) -> &'static str {
	const ENGLISH: [[&str; 2]; 7] = [
		["Monday", "Mon"],
		["Tuesday", "Tue"],
		["Wednesday", "Wed"],
		["Thursday", "Thu"],
		["Friday", "Fri"],
		["Saturday", "Sat"],
		["Sunday", "Sun"],
	];
	const SPANISH: [[&str; 2]; 7] = [
		["lunes", "lun"],
		["martes", "mar"],
		["miércoles", "mié"],
		["jueves", "jue"],
		["viernes", "vie"],
		["sábado", "sáb"],
		["domingo", "dom"],
	];
	let names = match super::language(cx) {
		super::Language::English => &ENGLISH,
		super::Language::Spanish => &SPANISH,
	};
	names[day % 7][usize::from(short)]
}
