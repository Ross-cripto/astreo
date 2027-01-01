use super::texts;

texts! {
	console = "console" / "consola";
	console_number(number: usize) = "console {number}" / "consola {number}";
	another = "Another terminal" / "Otra terminal";
	rename = "Rename" / "Cambiar el nombre";
	close = "Close" / "Cerrar";
	opening = "Opening" / "Abriendo";
	ended = "It ended" / "Terminó";
	ended_with(code: i32) = "It ended with code {code}" / "Terminó con el código {code}";
	ended_by(signal: i32) = "Signal {signal} ended it" / "La señal {signal} la terminó";
	again = "Open it again" / "Abrirla otra vez";

	see_two = "See two things at once" / "Ver dos cosas a la vez";
	see_one = "Back to only one" / "Volver a una sola";
	resize = "Share out the room" / "Repartir el sitio";
	remove_changes = "Take out the changes" / "Quitar los cambios";
	remove_audit = "Take out the audit" / "Quitar la auditoría";
	remove_files = "Take out the files" / "Quitar los archivos";
	remove_preview = "Take out the preview" / "Quitar la vista previa";
	remove_terminal = "Take out the terminal" / "Quitar la terminal";

	nothing_touched = "Nothing has been touched yet" / "Aún no ha tocado nada";
}

#[cfg(feature = "sample")]
pub mod drawn {
	use super::texts;

	texts! {
		written_at_the_end = "It is written at the end" / "La escribe al terminar";
		web_is_off = "The site is off" / "La web está apagada";
		turn_on = "Turn it on" / "Encenderla";
	}
}
