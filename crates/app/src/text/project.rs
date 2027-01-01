use super::texts;

texts! {
	summary = "Overview" / "Resumen";
	tasks = "Tasks" / "Tareas";
	code = "Code" / "Código";
	harness = "Harness" / "Harness";
	settings_of(project: &str) = "Settings of {project}" / "Ajustes de {project}";
}
