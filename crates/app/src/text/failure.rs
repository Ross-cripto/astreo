//! What to say when something did not work, and what the person can do about it.

use astreo_engine::{
	ComputerFailure, Failure, GitError, PhotoFailure, ProjectFailure, StoreError, link::NotArrived,
	reach::CopyFailure,
};
use gpui::{App, SharedString};

use super::{halt, harness, secrets, texts};

texts! {
	only_there = "That is done on the computer that has the projects" / "Eso se hace en el ordenador que tiene los proyectos";
	key_not_arrived = "A key may not have been saved" / "Puede que una clave no se haya guardado";
	key_not_arrived_do(name: &str) = "Look for {name} in its project, and write it again if it isn’t there." / "Busca {name} en su proyecto y, si no está, escríbela otra vez.";
	any_key_not_arrived_do = "Write it again in its project." / "Escríbela otra vez en su proyecto.";
	file_not_arrived = "A file may not have arrived" / "Puede que un archivo no haya llegado";
	file_not_arrived_do = "Bring it again if it isn’t there." / "Tráelo otra vez si no está.";
	last_not_arrived = "What you asked for last may not have arrived" / "Puede que lo último que pediste no haya llegado";
	too_big_to_send = "That is too big to send to the other computer" / "Eso es demasiado grande para enviarlo al otro ordenador";
	home_unreadable = "Astreo can’t read which computer you were using" / "Astreo no puede leer qué ordenador usabas";
	home_unreadable_do = "These are the projects of this one. To go back to the other, add it again in Settings." / "Estos son los proyectos de este. Para volver al otro, conéctalo otra vez en Ajustes.";
	no_changes = "Git can't say what a task changed" / "Git no puede decir qué ha cambiado una tarea";
	own_mistake = "Something failed inside Astreo" / "Algo ha fallado dentro de Astreo";
	own_mistake_do = "Try again what you were doing." / "Prueba otra vez lo que estabas haciendo.";
	close = "Close" / "Cerrar";
	try_again = "Try again" / "Probar otra vez";
	quit = "Quit" / "Salir";

	newer = "Your data is from a newer Astreo" / "Tus datos son de un Astreo más nuevo";
	newer_do = "Update this one to open them. Nothing was changed." / "Actualiza este para abrirlos. No se ha tocado nada.";
	in_use = "Astreo is already open" / "Astreo ya está abierto";
	in_use_do = "Close the other window and try again." / "Cierra la otra ventana y prueba otra vez.";
	damaged = "Your data can't be read" / "No se pueden leer tus datos";
	unread = "Some of your data can't be read" / "Hay datos tuyos que no se pueden leer";
	unread_do = "It was left as it was." / "Se han dejado como estaban.";
	full = "There is no room on the disk" / "No queda sitio en el disco";
	full_do = "What you do now is not being saved." / "Lo que hagas ahora no se está guardando.";
	denied = "Astreo can't write its data" / "Astreo no puede escribir sus datos";
	not_saved = "Your data could not be saved" / "No se han podido guardar tus datos";

	stopped = "Astreo has stopped" / "Astreo se ha parado";
	stopped_do = "Something failed inside. What was done before that is saved." / "Algo ha fallado por dentro. Lo que se hizo antes está guardado.";

	not_found = "That folder is not there" / "Esa carpeta no está";
	not_a_folder = "That is not a folder" / "Eso no es una carpeta";
	unreadable = "Astreo can't read that folder" / "Astreo no puede leer esa carpeta";
	empty_name = "A project needs a name" / "Un proyecto necesita un nombre";
	taken = "That folder is already another project" / "Esa carpeta ya es otro proyecto";

	file_not_found = "That file is not there" / "Ese archivo no está";
	not_a_file = "A folder can't be brought" / "Una carpeta no se puede traer";
	too_big = "That file is too big" / "Ese archivo es demasiado grande";
	not_copied = "It could not be brought" / "No se ha podido traer";
	not_signed_in(name: &str) = "Could not sign in to {name}" / "No se ha podido entrar en {name}";
	not_signed_out(name: &str) = "Could not sign out of {name}" / "No se ha podido salir de {name}";
	copies_kept[count] = "1 copy has work that is not saved" | "{count} copies have work that is not saved" / "1 copia tiene trabajo sin guardar" | "{count} copias tienen trabajo sin guardar";
	copies_kept_do = "They were not deleted." / "No se han borrado.";
	startup = "Could not change how Astreo starts" / "No se ha podido cambiar el arranque";

	no_photo = "That photo is not there" / "Esa foto no está";
	photo_unreadable = "Astreo can't read that photo" / "Astreo no puede leer esa foto";
	not_a_picture = "Astreo can't open that as a picture" / "Astreo no puede abrir eso como imagen";
	photo_too_big = "That photo is too big" / "Esa foto es demasiado grande";
}

/// What happened, in one line, and a second one with what to do or what the system said.
pub fn say(failure: &Failure, cx: &App) -> (SharedString, Option<String>) {
	match failure {
		Failure::Store(error) => {
			let (what, more) = say_store(error, cx);
			(what.into(), more)
		}
		Failure::Computer(failure) => match failure {
			ComputerFailure::SignIn(service) => (not_signed_in(service.name(), cx).into(), None),
			ComputerFailure::SignOut(service) => (not_signed_out(service.name(), cx).into(), None),
			ComputerFailure::CopiesKept { count } => (
				copies_kept(*count, cx).into(),
				Some(copies_kept_do(cx).into()),
			),
			ComputerFailure::Startup { detail } => (startup(cx).into(), Some(detail.clone())),
		},
		Failure::Project(failure) => {
			let (what, path) = match failure {
				ProjectFailure::NotFound { path } => (not_found(cx), Some(path)),
				ProjectFailure::NotAFolder { path } => (not_a_folder(cx), Some(path)),
				ProjectFailure::Unreadable { path } => (unreadable(cx), Some(path)),
				ProjectFailure::EmptyName => (empty_name(cx), None),
				ProjectFailure::Taken { path } => (taken(cx), Some(path)),
			};
			(what.into(), path.map(|path| path.display().to_string()))
		}
		Failure::Copy(failure) => match failure {
			CopyFailure::NotFound { path } => {
				(file_not_found(cx).into(), Some(path.display().to_string()))
			}
			CopyFailure::NotAFile { path } => {
				(not_a_file(cx).into(), Some(path.display().to_string()))
			}
			CopyFailure::TooBig { path } => (too_big(cx).into(), Some(path.display().to_string())),
			CopyFailure::Failed { detail } => (not_copied(cx).into(), Some(detail.clone())),
		},
		Failure::Harness(failure) => (harness::failure(failure, cx).into(), None),
		Failure::Key(failure) => secrets::failure(failure, cx),
		Failure::Git(error) => (halt::not_begun(cx).into(), say_git(error, cx)),
		Failure::Changes(error) => (no_changes(cx).into(), say_git(error, cx)),
		Failure::Job => (own_mistake(cx).into(), Some(own_mistake_do(cx).into())),
		Failure::OnlyThere => (only_there(cx).into(), None),
		Failure::HomeUnreadable { detail } => (
			home_unreadable(cx).into(),
			Some(format!("{} {detail}", home_unreadable_do(cx))),
		),
		Failure::NotArrived(what) => match what {
			NotArrived::Key(name) => (
				key_not_arrived(cx).into(),
				Some(match &**name {
					"" => any_key_not_arrived_do(cx).into(),
					name => key_not_arrived_do(name, cx),
				}),
			),
			NotArrived::File => (
				file_not_arrived(cx).into(),
				Some(file_not_arrived_do(cx).into()),
			),
			NotArrived::Last => (last_not_arrived(cx).into(), None),
			NotArrived::TooBig => (too_big_to_send(cx).into(), None),
		},
		Failure::Photo(failure) => {
			let (what, path) = match failure {
				PhotoFailure::NotFound { path } => (no_photo(cx), path),
				PhotoFailure::Unreadable { path } => (photo_unreadable(cx), path),
				PhotoFailure::NotAPicture { path } => (not_a_picture(cx), path),
				PhotoFailure::TooBig { path } => (photo_too_big(cx), path),
			};
			(what.into(), Some(path.display().to_string()))
		}
	}
}

fn say_git(error: &GitError, cx: &App) -> Option<String> {
	Some(match error {
		GitError::Failed(detail) => detail.clone(),
		GitError::NoGit => halt::no_git(cx).into(),
		GitError::NotOwned => halt::not_owned(cx).into(),
		GitError::Gone => halt::no_folder(cx).into(),
		GitError::Busy => halt::git_busy(cx).into(),
		_ => return None,
	})
}

pub fn say_store(error: &StoreError, cx: &App) -> (&'static str, Option<String>) {
	match error {
		StoreError::Newer { .. } => (newer(cx), Some(newer_do(cx).into())),
		StoreError::InUse => (in_use(cx), Some(in_use_do(cx).into())),
		StoreError::Damaged { detail } => (damaged(cx), Some(detail.clone())),
		StoreError::Unread { .. } => (unread(cx), Some(unread_do(cx).into())),
		StoreError::Full => (full(cx), Some(full_do(cx).into())),
		StoreError::Denied { detail } => (denied(cx), Some(detail.clone())),
		StoreError::Other { detail } => (not_saved(cx), Some(detail.clone())),
	}
}
