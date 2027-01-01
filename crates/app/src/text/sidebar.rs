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
	close_task = "Mark as done" / "Dar por cerrada";
	closed = "closed" / "cerrada";
	undo = "Undo" / "Deshacer";

	needs_answer = "Has a question for you" / "Te pregunta algo";
	needs_plan = "Approve the plan" / "Aprueba el plan";
	needs_review = "Ready to review" / "Lista para revisar";
	needs_review_and_answer = "Ready, with a question" / "Lista, con una pregunta";
	paused = "Paused" / "En pausa";
	sent = "PR sent, no answer yet" / "PR enviado, sin respuesta";
}
