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

	find_folder = "Find the folder" / "Buscar la carpeta";
}
