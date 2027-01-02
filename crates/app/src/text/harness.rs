//! The words of a harness: its steps, its guardrails and what each one watches.

use astreo_engine::{
	HarnessFailure,
	audit::CheckKind,
	limits::{Act, Area, BranchUse, Guardrail, Measure, Name, PathUse, Stage, Starting},
};
use gpui::App;

use super::texts;
use crate::look;

texts! {
	harness_of(project: &str) = "Harness of {project}" / "Harness de {project}";
	guardrails = "Guardrails" / "Guardrails";
	agents = "Agents" / "Agentes";
	see_all(count: usize) = "See all {count}" / "Ver los {count}";
	new = "New" / "Nuevo";
	tried = "tried" / "probado";
	rounds[count] = "If they find something it goes back to Write, once" | "If they find something it goes back to Write, up to {count} times"
		/ "Si encuentran algo, vuelve a Escribir, una vez" | "Si encuentran algo, vuelve a Escribir, hasta {count} veces";
	unreadable = "This harness can't be read" / "No se puede leer este harness";
	repair = "Repair it" / "Repararlo";
	goes_away = "goes away" / "se quita";
	as_it_came = "as it came" / "vuelve a como venía";
	nameless = "One without a name" / "Uno sin nombre";

	never = "What do you never want to happen?" / "¿Qué no quieres que pase nunca?";
	tell_helper = "Tell the helper" / "Cuéntaselo a Ayudante";
	losing_data = "Losing data" / "Que se pierdan datos";
	not_on_phones = "Not showing on phones" / "Que no se vea en el móvil";
	nobody_reads_it = "Code that nobody reads" / "Que no haya quien lea el código";

	dont_want = "Write what you don't want to happen" / "Escribe qué no quieres que pase";
	want_changed = "Write what you want to change" / "Escribe qué quieres cambiar";

	plan = "Plan" / "Planear";
	write = "Write" / "Escribir";
	check = "Check" / "Comprobar";
	review = "Review" / "Revisar";
	audit = "Audit" / "Auditoría";

	interface = "Interface" / "Interfaz";
	code = "Code" / "Código";
	reading = "Readability" / "Legibilidad";
	data = "Data" / "Datos";
	tests = "Tests" / "Pruebas";
	security = "Security" / "Seguridad";

	works_in_a_copy = "Works in a copy, not in your folder" / "Trabaja en una copia, no en tu carpeta";
	no_keys = "Doesn't see your keys" / "No ve tus claves";
	nothing_leaves = "Nothing leaves the computer without your yes" / "Nada sale del equipo sin tu sí";

	stops = "stopped" / "se para";
	asks = "asks you" / "te pregunta";
	warns = "tells you" / "te avisa";

	or = "or" / "o";
	but = "except" / "menos";
	run = "Run" / "Ejecutar";
	read = "Read" / "Leer";
	change = "Change" / "Cambiar";
	delete = "Delete" / "Borrar";
	outside = "outside the copy" / "fuera de la copia";
	push = "Push" / "Subir";
	force_push = "Force-push" / "Subir a la fuerza";
	merge = "Merge" / "Fusionar";
	any_branch = "any branch" / "cualquier rama";
	protected_branch = "a protected branch" / "una rama protegida";
	the_branch = "the branch" / "la rama";
	send_to = "Send something to" / "Enviar algo a";
	connect_to = "Connect to" / "Conectar con";
	any_site = "any site" / "cualquier sitio";
	secret = "A key in a command, a commit or a message" / "Una clave en un comando, un commit o un mensaje";
	week(share: u64, agent: &str) = "{share}% of the week of {agent}" / "{share} % de la semana de {agent}";
	task_tokens(count: u64) = "{count} tokens in a task" / "{count} tokens en una tarea";
	same_failure(count: u64) = "The same failure {count} times in a row" / "El mismo fallo {count} veces seguidas";
	more_tasks(count: u64) = "More than {count} tasks at once" / "Más de {count} tareas a la vez";
	more_bots(count: u64) = "More than {count} bots at once" / "Más de {count} bots a la vez";

	ends_with_tests = "No task ends until the tests pass" / "Ninguna tarea termina hasta que pasan las pruebas";
	ends_with_types = "No task ends until the types are right" / "Ninguna tarea termina hasta que los tipos están bien";
	ends_with_lint = "No task ends until the lint passes" / "Ninguna tarea termina hasta que pasa el lint";
	ends_with_build = "No task ends until it builds" / "Ninguna tarea termina hasta que compila";

	everywhere = "In all projects" / "En todos los proyectos";
	only_in(project: &str) = "Only in {project}" / "Solo en {project}";
	take_out(name: &str) = "Take out «{name}»?" / "¿Quito «{name}»?";
	change_for(old: &str, new: &str) = "Change «{old}» for «{new}»?" / "¿Cambio «{old}» por «{new}»?";
	add_it(name: &str) = "Add «{name}»?" / "¿Añado «{name}»?";
	change_it(name: &str) = "Change «{name}»?" / "¿Cambio «{name}»?";
	no = "No" / "No";
	yes_add = "Add it" / "Añadirlo";
	when_it_runs = "runs each time a task ends" / "se ejecuta cada vez que acaba una tarea";
	lines[count] = "1 line" | "{count} lines" / "1 línea" | "{count} líneas";
	yes_take_out = "Take it out" / "Quitarlo";
	yes_change = "Change it" / "Cambiarlo";

	refused = "That guardrail doesn't do what it says" / "Ese guardrail no hace lo que dice";
	gone = "That guardrail is not there any more" / "Ese guardrail ya no está";
}

pub fn stage(stage: Stage, cx: &App) -> &'static str {
	match stage {
		Stage::Plan => plan(cx),
		Stage::Write => write(cx),
		Stage::Check => check(cx),
		Stage::Review => review(cx),
		Stage::Audit => audit(cx),
	}
}

pub fn area(area: Area, cx: &App) -> &'static str {
	match area {
		Area::Interface => interface(cx),
		Area::Code => code(cx),
		Area::Reading => reading(cx),
		Area::Data => data(cx),
		Area::Tests => tests(cx),
		Area::Security => security(cx),
	}
}

pub fn name(guardrail: &Guardrail, cx: &App) -> String {
	name_of(&guardrail.name, cx)
}

pub fn name_of(name: &Name, cx: &App) -> String {
	match name {
		Name::Own(name) => name.clone(),
		Name::Starting(Starting::Copy) => works_in_a_copy(cx).into(),
		Name::Starting(Starting::Keys) => no_keys(cx).into(),
		Name::Starting(Starting::Leaving) => nothing_leaves(cx).into(),
	}
}

pub fn act(act: Act, cx: &App) -> &'static str {
	match act {
		Act::Stop => stops(cx),
		Act::Ask => asks(cx),
		Act::Warn => warns(cx),
	}
}

pub fn path_uses(does: &[PathUse], cx: &App) -> String {
	let does = does.iter().map(|does| match does {
		PathUse::Read => read(cx),
		PathUse::Write => change(cx),
		PathUse::Delete => delete(cx),
	});
	either(does, cx)
}

pub fn branch_uses(does: &[BranchUse], cx: &App) -> String {
	let does = does.iter().map(|does| match does {
		BranchUse::Write => change(cx),
		BranchUse::Push => push(cx),
		BranchUse::Force => force_push(cx),
		BranchUse::Erase => delete(cx),
		BranchUse::Merge => merge(cx),
	});
	either(does, cx)
}

pub fn amount(of: Measure, at: u64, cx: &App) -> String {
	match of {
		Measure::Week(agent) => week(at, look::agent_name(agent), cx),
		Measure::TaskTokens => task_tokens(at, cx),
		Measure::SameFailure => same_failure(at, cx),
		Measure::Tasks => more_tasks(at, cx),
		Measure::Bots => more_bots(at, cx),
	}
}

pub fn ends_with(check: CheckKind, cx: &App) -> &'static str {
	match check {
		CheckKind::Tests => ends_with_tests(cx),
		CheckKind::Types => ends_with_types(cx),
		CheckKind::Lint => ends_with_lint(cx),
		CheckKind::Build => ends_with_build(cx),
	}
}

pub fn failure(failure: &HarnessFailure, cx: &App) -> &'static str {
	match failure {
		HarnessFailure::Refused(_) => refused(cx),
		HarnessFailure::Gone => gone(cx),
	}
}

/// «Cambiar, subir o borrar»: the first as it starts a sentence and the rest inside it.
fn either(words: impl ExactSizeIterator<Item = &'static str>, cx: &App) -> String {
	let last = words.len().saturating_sub(1);
	let mut sentence = String::new();
	for (at, word) in words.enumerate() {
		match at {
			0 => {
				sentence.push_str(word);
				continue;
			}
			_ if at == last => {
				sentence.push(' ');
				sentence.push_str(or(cx));
				sentence.push(' ');
			}
			_ => sentence.push_str(", "),
		}
		sentence.extend(word.chars().flat_map(char::to_lowercase));
	}
	sentence
}
