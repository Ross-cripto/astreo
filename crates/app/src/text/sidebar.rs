use super::texts;

texts! {
	projects = "Projects" / "Proyectos";
	hide = "Hide the sidebar" / "Esconder la columna";
	show = "Show the sidebar" / "Enseñar la columna";
	new_task = "New task" / "Nueva tarea";
	new_task_in(project: &str) = "New task in {project}" / "Nueva tarea en {project}";
	search = "Search" / "Buscar";
	shown_tasks = "Which tasks show" / "Qué tareas se ven";
	all = "All" / "Todo";
	your_turn = "Your turn" / "Te toca";
	working = "Working" / "Trabajando";
	bots = "Bots" / "Bots";
	new_bot = "New bot" / "Nuevo bot";
	see_all = "See all" / "Ver todos";
	board = "See every task on a board" / "Ver todas las tareas en un tablero";
	add_project = "Add a project" / "Añadir proyecto";
	of_others = "Of others" / "De otros";
	boxed = "boxed" / "en caja";
	settings = "Settings" / "Ajustes";
	on_the_way = "On the way" / "De camino";
	or_alone(day: &str) = "or by itself, {day}" / "o sola, {day}";
	close_task = "Mark as done" / "Dar por cerrada";
	closed = "closed" / "cerrada";
	undo = "Undo" / "Deshacer";
	add_first = "Add the first one" / "Añadir el primero";
	more_of(project: &str) = "More about {project}" / "Más de {project}";
	rename = "Rename" / "Cambiar nombre";
	move_up = "Move up" / "Subir";
	move_down = "Move down" / "Bajar";
	remove = "Take out of the sidebar" / "Quitar de la barra";
	removed = "taken out" / "quitado de la barra";
	out_of_use = "no longer used" / "ya no se usa";
	no_folder = "no folder" / "sin carpeta";
	nothing_waits = "Nothing waits for you" / "Nada te espera";
	nothing_works = "Nothing is working" / "Nadie está trabajando";
	for_a_while(time: &str) = "for {time}" / "desde hace {time}";
	try_computer = "Try" / "Probar";

	needs_answer = "Has a question for you" / "Te pregunta algo";
	needs_plan = "Approve the plan" / "Aprueba el plan";
	needs_review = "Ready to review" / "Lista para revisar";
	needs_review_and_answer = "Ready, with a question" / "Lista, con una pregunta";
	paused = "Paused" / "En pausa";
	sent = "PR sent, no answer yet" / "PR enviado, sin respuesta";
}
