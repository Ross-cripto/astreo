use super::texts;

texts! {
	hide_panel = "Hide the panel" / "Esconder el panel";
	show_panel = "Show the panel" / "Enseñar el panel";
	more = "More" / "Más";

	worked(time: &str) = "Worked {time}" / "Trabajó {time}";
	files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	plan = "Plan" / "Plan";
	done_of(done: usize, total: usize) = "{done} of {total}" / "{done} de {total}";
	edit = "Edit" / "Editar";
	terminal = "Terminal" / "Terminal";
	limit = "Limit" / "Límite";
	stopped = "stopped" / "parado";

	unchecked[count] = "1 not checked" | "{count} not checked" / "1 sin comprobar" | "{count} sin comprobar";
	open_pull_request = "Open the PR" / "Abrir el PR";
	placeholder = "Ask for another change or a question" / "Pide otro cambio o pregunta";
	bring = "Bring something" / "Traer algo";
	dictate = "Dictate" / "Dictar";
	send = "Send" / "Enviar";
	copy_code = "Copy the code" / "Copiar el código";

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
