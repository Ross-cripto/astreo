use super::texts;

texts! {
	question = "What shall we do today?" / "¿Qué hacemos hoy?";
	first_question = "Where shall we start?" / "¿Por dónde empezamos?";
	first_in(project: &str) = "What shall we do first in {project}?" / "¿Qué hacemos primero en {project}?";
	placeholder = "Tell me in your own words" / "Cuéntamelo con tus palabras";
	first_placeholder = "Tell me what you want to do, or paste a link" / "Cuéntame qué quieres hacer, o pega un enlace";
	project = "Project" / "Proyecto";
	model = "Agent and model" / "Agente y modelo";
	base = "Where it starts from" / "De dónde parte";
	new_copy_of(branch: &str) = "new copy of {branch}" / "copia nueva de {branch}";
	checked_out = "the one in the folder" / "la que hay en la carpeta";
	no_agents = "No agent on this computer" / "No hay agentes en este ordenador";

	bring_project = "Bring a project I already have" / "Traer un proyecto que ya tengo";
	from_scratch = "Start one from scratch" / "Empezar uno desde cero";
	fix_others = "Fix something in a project of others" / "Arreglar algo en un proyecto de otros";

	no_folder = "Its folder is not there" / "Su carpeta no está";
	no_git = "Git is not on this computer" / "Git no está en este ordenador";
	not_a_repository = "Its folder is not a git repository" / "Su carpeta no es un repositorio de git";
	no_commits = "It has no commit to start from" / "No tiene ningún commit del que partir";
	not_owned = "Its folder belongs to another user" / "Su carpeta es de otro usuario";
	busy = "Another git is working in it" / "Otro git está trabajando en él";
	not_copied = "The project could not be copied" / "No se ha podido copiar el proyecto";
	not_started = "This task has not started" / "Esta tarea no ha empezado";
	find_folder = "Find the folder" / "Buscar la carpeta";

	new_project = "New project" / "Proyecto nuevo";
	write_to(name: &str) = "Write to {name}" / "Escribe a {name}";
	steps[count] = "1 step" | "{count} steps" / "1 paso" | "{count} pasos";
	yours = "Yours" / "Tuyo";
	of_others = "Of others" / "De otros";
	boxed = "Boxed" / "En caja";
	empty_ready = "Empty, ready to start" / "Vacío, listo para empezar";
	nothing_sent = "A copy in your account. Nothing is sent to them without your yes" / "Una copia en tu cuenta. Nada se les envía sin tu sí";
	change = "Change" / "Cambiar";
	unpin = "Take off the sidebar" / "Quitar de la barra";
	show_panel = "Show the panel" / "Enseñar el panel";
	more = "More" / "Más";
}
