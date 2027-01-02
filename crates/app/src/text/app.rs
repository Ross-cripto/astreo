//! Words of the app as a program of the system: its menu, what it is and its updates.

use super::texts;

texts! {
	about = "About Astreo" / "Acerca de Astreo";
	settings = "Settings…" / "Ajustes…";
	services = "Services" / "Servicios";
	hide = "Hide Astreo" / "Ocultar Astreo";
	hide_others = "Hide Others" / "Ocultar otros";
	show_all = "Show All" / "Mostrar todo";
	quit = "Quit Astreo" / "Salir de Astreo";

	file = "File" / "Archivo";
	new_task = "New Task" / "Nueva tarea";
	add_project = "Add a Project…" / "Añadir proyecto…";
	close_window = "Close Window" / "Cerrar ventana";

	edit = "Edit" / "Edición";
	undo = "Undo" / "Deshacer";
	redo = "Redo" / "Rehacer";
	cut = "Cut" / "Cortar";
	copy = "Copy" / "Copiar";
	paste = "Paste" / "Pegar";
	select_all = "Select All" / "Seleccionar todo";

	view = "View" / "Visualización";
	search = "Search…" / "Buscar…";
	toggle_sidebar = "Show or Hide the Sidebar" / "Mostrar u ocultar la columna";
	toggle_panel = "Show or Hide the Panel" / "Mostrar u ocultar el panel";

	window = "Window" / "Ventana";
	minimize = "Minimize" / "Minimizar";
	zoom = "Zoom" / "Zoom";

	help = "Help" / "Ayuda";
	on_github = "Astreo on GitHub" / "Astreo en GitHub";
	report = "Report a Problem" / "Informar de un problema";
	notices = "Notices and Licenses" / "Avisos y licencias";

	version(version: &str) = "Version {version}" / "Versión {version}";
	source = "Source code" / "Código fuente";
	close = "Close" / "Cerrar";

	ready(version: &str) = "Astreo {version}" / "Astreo {version}";
	ready_when = "on the next start" / "al volver a abrir";
	restart = "Restart" / "Reiniciar";
	newer = "new version" / "versión nueva";
	coming = "downloading…" / "descargando…";
	not_brought = "it could not be downloaded" / "no se pudo descargar";
	update = "Update" / "Actualizar";
}
