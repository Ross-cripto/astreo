//! What to say when something did not work, and what the person can do about it.

use astreo_engine::{Failure, ProjectFailure, StoreError, reach::CopyFailure};
use gpui::App;

use super::texts;

texts! {
	close = "Close" / "Cerrar";
	try_again = "Try again" / "Probar otra vez";
	quit = "Quit" / "Salir";

	newer = "Your data is from a newer Astreo" / "Tus datos son de un Astreo más nuevo";
	newer_do = "Update this one to open them. Nothing was changed." / "Actualiza este para abrirlos. No se ha tocado nada.";
	in_use = "Astreo is already open" / "Astreo ya está abierto";
	in_use_do = "Close the other window and try again." / "Cierra la otra ventana y prueba otra vez.";
	damaged = "Your data can't be read" / "No se pueden leer tus datos";
	full = "There is no room on the disk" / "No queda sitio en el disco";
	full_do = "What you do now is not being saved." / "Lo que hagas ahora no se está guardando.";
	denied = "Astreo can't write its data" / "Astreo no puede escribir sus datos";
	not_saved = "Your data could not be saved" / "No se han podido guardar tus datos";

	not_found = "That folder is not there" / "Esa carpeta no está";
	not_a_folder = "That is not a folder" / "Eso no es una carpeta";
	unreadable = "Astreo can't read that folder" / "Astreo no puede leer esa carpeta";
	empty_name = "A project needs a name" / "Un proyecto necesita un nombre";

	file_not_found = "That file is not there" / "Ese archivo no está";
	not_a_file = "A folder can't be brought" / "Una carpeta no se puede traer";
	too_big = "That file is too big" / "Ese archivo es demasiado grande";
	not_copied = "It could not be brought" / "No se ha podido traer";
}

/// What happened, in one line, and a second one with what to do or what the system said.
pub fn say(failure: &Failure, cx: &App) -> (&'static str, Option<String>) {
	match failure {
		Failure::Store(error) => say_store(error, cx),
		Failure::Project(failure) => {
			let (what, path) = match failure {
				ProjectFailure::NotFound { path } => (not_found(cx), Some(path)),
				ProjectFailure::NotAFolder { path } => (not_a_folder(cx), Some(path)),
				ProjectFailure::Unreadable { path } => (unreadable(cx), Some(path)),
				ProjectFailure::EmptyName => (empty_name(cx), None),
			};
			(what, path.map(|path| path.display().to_string()))
		}
		Failure::Copy(failure) => match failure {
			CopyFailure::NotFound { path } => {
				(file_not_found(cx), Some(path.display().to_string()))
			}
			CopyFailure::NotAFile { path } => (not_a_file(cx), Some(path.display().to_string())),
			CopyFailure::TooBig { path } => (too_big(cx), Some(path.display().to_string())),
			CopyFailure::Failed { detail } => (not_copied(cx), Some(detail.clone())),
		},
	}
}

pub fn say_store(error: &StoreError, cx: &App) -> (&'static str, Option<String>) {
	match error {
		StoreError::Newer { .. } => (newer(cx), Some(newer_do(cx).into())),
		StoreError::InUse => (in_use(cx), Some(in_use_do(cx).into())),
		StoreError::Damaged { detail } => (damaged(cx), Some(detail.clone())),
		StoreError::Full => (full(cx), Some(full_do(cx).into())),
		StoreError::Denied { detail } => (denied(cx), Some(detail.clone())),
		StoreError::Other { detail } => (not_saved(cx), Some(detail.clone())),
	}
}
