use astreo_engine::{KeyFailure, StorageFailure};
use gpui::{App, SharedString};

use super::texts;

texts! {
	add = "Add" / "Añadir";
	none = "No keys yet" / "Aún no hay claves";
	put_it = "Add it" / "Ponerla";
	asks(task: &str) = "{task} asks for it" / "La pide {task}";
	change(name: &str) = "Change {name}" / "Cambiar {name}";
	remove(name: &str) = "Remove {name}" / "Quitar {name}";
	removed(name: &str) = "{name} removed" / "{name} quitada";
	undo = "Undo" / "Deshacer";

	project = "Project" / "Proyecto";
	name = "Name" / "Nombre";
	name_like = "STRIPE_KEY" / "STRIPE_CLAVE";
	only_for = "Only for" / "Solo para";
	key = "Key" / "Clave";
	as_it_is = "The one it has" / "La que tiene";
	save = "Save" / "Guardar";
	cancel = "Cancel" / "Cancelar";
	refuse = "Don’t add it" / "No ponerla";

	no_name = "Its name is missing" / "Falta el nombre";
	bad_name = "Only letters, numbers and _" / "Solo letras, números y _";
	reserved_name = "The system uses that name" / "Ese nombre ya lo usa el sistema";
	taken_name = "There is one with that name" / "Ya hay una con ese nombre";
	bad_host(host: &str) = "{host} is not an address of the internet" / "{host} no es una dirección de internet";
	no_hosts = "Its address is missing" / "Falta su dirección";
	no_value = "The key is missing" / "Falta la clave";
	short_value = "It is too short for a key" / "Es demasiado corta para una clave";
	long_value = "It is too long for a key" / "Es demasiado larga para una clave";
	strange_value = "It has line breaks, or letters that don’t go in a key" / "Tiene saltos de línea o letras que no van en una clave";

	no_storage = "This computer has nowhere safe for the keys" / "Este equipo no tiene dónde guardar claves a salvo";
	no_storage_do = "Open GNOME Keyring or KWallet and try again." / "Abre GNOME Keyring o KWallet y prueba otra vez.";
	storage_closed = "The system’s keychain did not open" / "El llavero del sistema no se ha abierto";
	storage_lost = "The system’s keychain does not have that key any more" / "El llavero del sistema ya no tiene esa clave";
	storage_lost_do = "Change it to put it again." / "Cámbiala para ponerla otra vez.";
	storage_failed = "The system’s keychain failed" / "El llavero del sistema ha fallado";
}

pub fn failure(failure: &KeyFailure, cx: &App) -> (SharedString, Option<String>) {
	let what = match failure {
		KeyFailure::BadName => bad_name(cx),
		KeyFailure::ReservedName => reserved_name(cx),
		KeyFailure::TakenName => taken_name(cx),
		KeyFailure::BadHost(host) => return (bad_host(host, cx).into(), None),
		KeyFailure::NoHosts => no_hosts(cx),
		KeyFailure::ShortValue => short_value(cx),
		KeyFailure::LongValue => long_value(cx),
		KeyFailure::StrangeValue => strange_value(cx),
		KeyFailure::Storage(failure) => {
			let (what, more) = match failure {
				StorageFailure::Missing if cfg!(target_os = "macos") => (no_storage(cx), None),
				StorageFailure::Missing => (no_storage(cx), Some(no_storage_do(cx).into())),
				StorageFailure::Refused => (storage_closed(cx), None),
				StorageFailure::Lost => (storage_lost(cx), Some(storage_lost_do(cx).into())),
				StorageFailure::Other(said) => (storage_failed(cx), Some(said.clone())),
			};
			return (what.into(), more);
		}
	};
	(what.into(), None)
}
