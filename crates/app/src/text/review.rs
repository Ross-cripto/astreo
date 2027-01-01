use astreo_engine::{
	limits::{BranchUse, Deed, Measure, PathUse, SecretKind, Service},
	plan::{Delicate, Reason},
};
use gpui::App;

use super::{common, texts};
use crate::look;

texts! {
	nothing_to_audit = "Nothing has been done yet" / "Todavía no hay nada hecho";
	after_work(time: &str, worked: &str) = "{time}, after {worked} of work" / "{time}, tras {worked} de trabajo";
	kept_changing = "It kept changing after telling it" / "Siguió cambiando después de contarlo";

	unchecked[count] = "1 not checked" | "{count} not checked" / "1 sin comprobar" | "{count} sin comprobar";
	check = "Check" / "Comprobar";
	only_this = "Only this" / "Solo esta";
	asked_for = "asked for" / "pedido";
	unproven = "it says it tried it, and nothing proves it" / "dice que lo probó, y nada lo demuestra";
	changed_since = "the code changed after" / "el código cambió después";
	nothing_ran = "Nothing was run" / "No se ejecutó nada";

	checked = "Checked" / "Comprobado";
	tests[count] = "1 test" | "{count} tests" / "1 prueba" | "{count} pruebas";
	types = "Types" / "Tipos";
	lint = "Style" / "Estilo";
	build = "Build" / "Compilación";
	tests_of_all = "Tests" / "Pruebas";
	all_good = "all passed" / "todas bien";
	good = "without errors" / "sin errores";
	failed[count] = "1 failed" | "{count} failed" / "1 falla" | "{count} fallan";
	errors[count] = "1 error" | "{count} errors" / "1 error" | "{count} errores";
	warnings[count] = "1 warning" | "{count} warnings" / "1 aviso" | "{count} avisos";
	skipped[count] = "1 skipped" | "{count} skipped" / "1 saltada" | "{count} saltadas";
	ended_badly = "ended badly" / "terminó mal";
	only_a_part = "only a part" / "solo una parte";
	see_output = "See the output" / "Ver la salida";
	opened_files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	opened_pages[count] = "1 page" | "{count} pages" / "1 página" | "{count} páginas";
	opened_well = "opened without errors" / "sin errores al abrir";
	open_one(kind: &str) = "Open the {kind}" / "Abrir el {kind}";
	open_many(kind: &str) = "Open the {kind}s" / "Abrir los {kind}";
	open_files = "Open the files" / "Abrir los archivos";
	open_pages = "Open the pages" / "Abrir las páginas";

	what_changed = "What changed" / "Qué cambió";
	more_files[count] = "1 more file" | "{count} more files" / "1 archivo más" | "{count} archivos más";
	decided = "Decided without asking you" / "Decidió sin preguntarte";
	limits = "Limits" / "Límites";
	stopped = "Stopped" / "Se paró";
	asked_about = "You were asked about" / "Se te preguntó por";
	warned_of = "You were told of" / "Se te avisó de";
	you_said_yes = "you said yes" / "dijiste que sí";
	you_said_no = "you said no" / "dijiste que no";
	times(count: usize) = "{count} times" / "{count} veces";

	read_file = "a read of" / "una lectura de";
	write_file = "a change to" / "un cambio en";
	delete_file = "a deletion of" / "un borrado de";
	write_branch = "a direct change to" / "un cambio directo en";
	push_branch = "a direct push to" / "una subida directa a";
	force_branch = "a forced push to" / "una subida forzada a";
	erase_branch = "a deletion of the branch" / "un borrado de la rama";
	merge_branch = "a merge into" / "una fusión en";
	protected_branch = "a protected branch" / "una rama protegida";
	send_to = "something sent to" / "un envío a";
	connect_to = "a connection to" / "una conexión con";
	other_computer = "another computer" / "otro ordenador";
	the_command = "the command" / "el comando";
	private_key = "a private key in a text" / "una clave privada en un texto";
	key_of(service: &str) = "a key of {service} in a text" / "una clave de {service} en un texto";
	password_in_address = "a password inside an address" / "una contraseña dentro de una dirección";
	week_used(amount: u64, agent: &str) = "{amount} % of the week of {agent}" / "el {amount} % de la semana de {agent}";
	tokens_used(amount: &str) = "{amount} tokens in the task" / "{amount} tokens en la tarea";
	same_failure(amount: u64) = "the same failure {amount} times in a row" / "el mismo fallo {amount} veces seguidas";
	tasks_at_once(amount: u64) = "{amount} tasks at once" / "{amount} tareas a la vez";
	bots_at_once(amount: u64) = "{amount} bots at once" / "{amount} bots a la vez";
	unclear = "a command that can't be followed" / "un comando que no se puede seguir";

	changed_files = "Changed files" / "Archivos cambiados";
	search_changes = "Search in the changes" / "Buscar en los cambios";
	one_column = "See in one column" / "Ver en una columna";
	two_columns = "See in two columns" / "Ver en dos columnas";
	show_same[count] = "Show 1 unchanged line" | "Show {count} unchanged lines" / "Enseñar 1 línea igual" | "Enseñar {count} líneas iguales";
	no_changes = "No changes yet" / "Todavía no hay cambios";
	binary = "It is not text" / "No es texto";
	too_large = "Too large to show here" / "Demasiado grande para verlo aquí";
	too_many = "There are too many new files to show them all" / "Hay demasiados archivos nuevos para enseñarlos todos";
	repository = "It is another repository" / "Es otro repositorio";
	closed = "The computer does not let it be opened" / "El ordenador no deja abrirlo";
	was_deleted = "Deleted" / "Borrado";
	came_from(path: &str) = "It was {path}" / "Antes era {path}";
	found_of(at: usize, count: usize) = "{at} of {count}" / "{at} de {count}";
	nothing_found = "Nothing" / "Nada";
	previous_found = "Previous one" / "Anterior";
	next_found = "Next one" / "Siguiente";
	close_search = "Close the search" / "Cerrar la búsqueda";

	comment_line(line: u32) = "Comment line {line}" / "Comentar la línea {line}";
	comments[count] = "1 comment" | "{count} comments" / "1 comentario" | "{count} comentarios";
	comments_to_send[count] = "1 comment to send" | "{count} comments to send" / "1 comentario sin enviar" | "{count} comentarios sin enviar";
	not_sent = "not sent" / "sin enviar";
	lines_gone = "these lines are gone" / "estas líneas ya no están";
	change = "Change" / "Cambiar";
	remove = "Remove" / "Quitar";
	note_about_line(line: u32) = "What about line {line}?" / "¿Qué pasa con la línea {line}?";
	note_about_lines(first: u32, last: u32) = "What about lines {first} to {last}?" / "¿Qué pasa con las líneas {first} a {last}?";
	add = "Add" / "Añadir";
	save = "Save" / "Guardar";
	cancel = "Cancel" / "Cancelar";
	send = "Send" / "Enviar";

	sent_notes[count] = "1 comment on the changes" | "{count} comments on the changes" / "1 comentario en los cambios" | "{count} comentarios en los cambios";
	check_this = "Check what nobody has checked" / "Comprueba lo que está sin comprobar";
	check_these = "Check" / "Comprueba";
	plan_approved = "Go ahead with the plan" / "Adelante con el plan";

	many_files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
	touches_data = "Touches data" / "Toca datos";
	touches_sign_in = "Touches the sign-in" / "Toca el acceso";
	touches_payments = "Touches payments" / "Toca pagos";
	proof = "Proof" / "Prueba";
	comment_part(part: &str) = "Comment «{part}»" / "Comentar «{part}»";
	plan_placeholder = "What would you change in the plan?" / "¿Qué cambiarías del plan?";
	part_placeholder = "What would you change in this?" / "¿Qué cambiarías de esto?";
}

/// What a limit saw, and the name that goes after it written as code.
pub fn deed(deed: &Deed, cx: &App) -> (String, Option<String>) {
	let named = |what: &'static str, name: &str| (what.to_owned(), Some(name.to_owned()));
	match deed {
		Deed::Command(words) => named(the_command(cx), words),
		Deed::Path { does, path } => {
			let what = match does {
				PathUse::Read => read_file(cx),
				PathUse::Write => write_file(cx),
				PathUse::Delete => delete_file(cx),
			};
			named(what, path)
		}
		Deed::Branch { does, name } => {
			let what = match does {
				BranchUse::Write => write_branch(cx),
				BranchUse::Push => push_branch(cx),
				BranchUse::Force => force_branch(cx),
				BranchUse::Erase => erase_branch(cx),
				BranchUse::Merge => merge_branch(cx),
			};
			match name {
				Some(name) => named(what, name),
				None => (format!("{what} {}", protected_branch(cx)), None),
			}
		}
		Deed::Host { name, sends } => {
			let what = if *sends { send_to(cx) } else { connect_to(cx) };
			match name {
				Some(name) => named(what, name),
				None => (format!("{what} {}", other_computer(cx)), None),
			}
		}
		Deed::Secret(SecretKind::PrivateKey) => (private_key(cx).to_owned(), None),
		Deed::Secret(SecretKind::Address) => (password_in_address(cx).to_owned(), None),
		Deed::Secret(SecretKind::Token(service)) => (key_of(service_name(*service), cx), None),
		Deed::Amount { of, amount } => {
			let what = match of {
				Measure::Week(agent) => week_used(*amount, look::agent_name(*agent), cx),
				Measure::TaskTokens => tokens_used(&common::thousands(*amount), cx),
				Measure::SameFailure => same_failure(*amount, cx),
				Measure::Tasks => tasks_at_once(*amount, cx),
				Measure::Bots => bots_at_once(*amount, cx),
			};
			(what, None)
		}
		Deed::Unclear => (unclear(cx).to_owned(), None),
	}
}

fn service_name(service: Service) -> &'static str {
	match service {
		Service::Anthropic => "Anthropic",
		Service::Aws => "AWS",
		Service::GitHub => "GitHub",
		Service::GitLab => "GitLab",
		Service::Google => "Google",
		Service::HuggingFace => "Hugging Face",
		Service::Npm => "npm",
		Service::OpenAi => "OpenAI",
		Service::PyPi => "PyPI",
		Service::SendGrid => "SendGrid",
		Service::Slack => "Slack",
		Service::Stripe => "Stripe",
		Service::Telegram => "Telegram",
	}
}

/// Something delicate that a change touches.
pub fn touches(delicate: Delicate, cx: &App) -> &'static str {
	match delicate {
		Delicate::Data => touches_data(cx),
		Delicate::SignIn => touches_sign_in(cx),
		Delicate::Payments => touches_payments(cx),
	}
}

/// Why a plan waits for a yes.
pub fn reason(reason: Reason, cx: &App) -> String {
	match reason {
		Reason::Touches(delicate) => touches(delicate, cx).to_owned(),
		Reason::Files(files) => many_files(files, cx),
	}
}
