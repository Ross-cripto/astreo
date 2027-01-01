//! The web of a task: what it says while it is not on.

use std::io::ErrorKind;

use astreo_engine::{
	Halt,
	browser::OpenError,
	web::{NoGround, WebTrouble},
};
use gpui::App;

use super::{halt, texts};

texts! {
	web = "The task's web" / "La web de la tarea";
	is_off = "The web is off" / "La web está apagada";
	turn_on = "Turn it on" / "Encenderla";
	turn_off = "Turn it off" / "Apagarla";
	starting = "Turning the web on" / "Encendiendo la web";
	stop = "Stop" / "Parar";
	try_again = "Try again" / "Probar otra vez";
	other = "Another command…" / "Otra orden…";
	command = "What starts it" / "Con qué se enciende";
	command_example = "npm run dev" / "npm run dev";
	write_command = "Write what starts it" / "Escribir con qué se enciende";
	browser_gone = "The browser closed by itself" / "El navegador se ha cerrado";
	open_again = "Open it again" / "Abrirlo otra vez";

	not_begun = "This task has no code yet" / "Esta tarea aún no tiene código";
	no_browser = "There is no browser to see it with" / "Falta un navegador con el que verla";
	no_browser_do = "Install Chrome, Brave, Edge or Chromium." / "Instala Chrome, Brave, Edge o Chromium.";
	browser_failed = "The browser did not open" / "El navegador no se ha abierto";
	full = "There is no room on the disk." / "No queda sitio en el disco.";
	nothing_to_run = "The project doesn't say how its web starts" / "El proyecto no dice cómo se enciende su web";
	no_program(program: &str) = "{program} is not installed" / "Falta instalar {program}";
	not_started = "The web could not start" / "La web no ha podido arrancar";
	ended = "The web turned off by itself" / "La web se ha apagado sola";
}

/// The place of the task is the one of its agent.
fn place(halt: Halt, cx: &App) -> (String, Option<String>) {
	let said = halt::say_halt(&halt, "", cx);
	(said.what, said.detail)
}

/// What happened, and what to do about it or what the system said.
pub fn say(trouble: &WebTrouble, cx: &App) -> (String, Option<String>) {
	match trouble {
		WebTrouble::Ground(NoGround::NotBegun) => (not_begun(cx).into(), None),
		WebTrouble::Ground(NoGround::Copy(error)) => place(Halt::Copy(error.clone()), cx),
		WebTrouble::Ground(NoGround::Wall(error)) => place(Halt::Wall(error.clone()), cx),
		WebTrouble::NoBrowser => (no_browser(cx).into(), Some(no_browser_do(cx).into())),
		WebTrouble::Browser(error) => {
			let detail = match error {
				OpenError::Folder(ErrorKind::StorageFull) => Some(full(cx).into()),
				OpenError::Folder(kind) | OpenError::Start(kind) => Some(kind.to_string()),
				OpenError::Broken => None,
			};
			(browser_failed(cx).into(), detail)
		}
		WebTrouble::NothingToRun => (nothing_to_run(cx).into(), None),
		WebTrouble::NoProgram(program) => {
			let name = program.rsplit('/').next().unwrap_or(program);
			(no_program(name, cx), None)
		}
		WebTrouble::Start(kind) => (not_started(cx).into(), Some(kind.to_string())),
		WebTrouble::Ended { .. } => (ended(cx).into(), None),
	}
}
