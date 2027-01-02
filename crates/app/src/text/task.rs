use gpui::App;

use super::texts;

texts! {
	hide_panel = "Hide the panel" / "Esconder el panel";
	show_panel = "Show the panel" / "Enseñar el panel";
	more = "More" / "Más";
	open_result(path: &str) = "Open {path}" / "Abrir {path}";
	open_line(path: &str, number: u32) = "Open {path}, line {number}" / "Abrir {path}, línea {number}";
	model_and_asking = "Model and permissions" / "Modelo y permisos";
	does_not_ask = "Does not ask" / "No pregunta";
	asks_first = "Asks first" / "Pregunta antes";
	only_plans = "Only plans" / "Solo planea";
	rename = "Rename" / "Cambiar el nombre";
	copy_branch = "Copy the branch" / "Copiar la rama";
	show_in_finder = "Show in Finder" / "Mostrar en el Finder";
	show_folder = "Show its folder" / "Mostrar su carpeta";
	close = "Close the task" / "Cerrar la tarea";

	worked(time: &str) = "Worked {time}" / "Trabajó {time}";
	worked_untimed = "Worked" / "Trabajó";
	files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	plan = "Plan" / "Plan";
	done_of(done: usize, total: usize) = "{done} of {total}" / "{done} de {total}";
	edit = "Edit" / "Editar";
	terminal = "Terminal" / "Terminal";
	limit = "Limit" / "Límite";
	stopped = "stopped" / "parado";
	read = "Read" / "Leer";
	search = "Search" / "Buscar";
	web = "Web" / "Web";
	tool = "Tool" / "Herramienta";
	looked_files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	looked_searches[count] = "1 search" | "{count} searches" / "1 búsqueda" | "{count} búsquedas";

	unchecked[count] = "1 not checked" | "{count} not checked" / "1 sin comprobar" | "{count} sin comprobar";
	open_pull_request = "Open the PR" / "Abrir el PR";
	placeholder = "Ask for another change or a question" / "Pide otro cambio o pregunta";
	bring = "Bring something" / "Traer algo";
	dictate = "Dictate" / "Dictar";
	send = "Send" / "Enviar";
	stop = "Stop" / "Parar";
	copy_code = "Copy the code" / "Copiar el código";
	wants_to_remember = "Wants to remember" / "Quiere recordar";

	changes = "Changes" / "Cambios";
	audit = "Audit" / "Auditoría";
	project_files = "Files" / "Archivos";
	preview = "Preview" / "Vista previa";
	full_screen = "Read in full screen" / "Leer a pantalla completa";
	smaller = "Back to the conversation" / "Volver a la conversación";
	mark_read = "Mark as read" / "Marcar como leído";
	previous_file = "Previous file" / "Archivo anterior";
	next_file = "Next file" / "Archivo siguiente";
	read_of(read: usize, total: usize) = "{read} of {total} read" / "{read} de {total} leídos";
	same_lines[count] = "1 unchanged line" | "{count} unchanged lines" / "1 línea igual" | "{count} líneas iguales";
}

pub fn looked(files: usize, searches: usize, cx: &App) -> String {
	match (files, searches) {
		(files, 0) => looked_files(files, cx),
		(0, searches) => looked_searches(searches, cx),
		_ => format!(
			"{}, {}",
			looked_files(files, cx),
			looked_searches(searches, cx)
		),
	}
}
