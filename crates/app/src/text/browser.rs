//! The browser inside Astreo: the preview of a task and the page of a bot.

use astreo_engine::browser::{Kind, Pointed};
use gpui::App;

use super::{Language, language, texts};

texts! {
	reload = "Reload" / "Recargar";
	stop_loading = "Stop loading" / "Dejar de cargar";
	back = "Back" / "Atrás";
	forward = "Forward" / "Adelante";
	address = "Address" / "Dirección";
	point = "Point at something on the page" / "Señalar algo de la página";
	as_phone = "See it as on a phone" / "Ver como en el móvil";
	open_outside = "Open in the browser" / "Abrir en el navegador";

	what_about_it = "What about it?" / "¿Qué le pasa?";
	broke = "This page broke" / "Esta página se ha roto";

	understood = "OK" / "Vale";
	accept = "OK" / "Aceptar";
	cancel = "Cancel" / "Cancelar";
	answer = "Answer" / "Respuesta";
	color = "Colour" / "Color";
	unsaved = "What you wrote on this page is not saved" / "Lo que has escrito en esta página no está guardado";
	leave = "Leave" / "Salir";
	stay = "Stay" / "Quedarse";

	keep = "Save" / "Guardar";
	downloading = "Downloading" / "Descargando";
	not_kept = "Could not be saved" / "No se ha podido guardar";
	not_downloaded = "Could not be downloaded" / "No se ha podido descargar";

	button = "Button" / "Botón";
	link = "Link" / "Enlace";
	field = "Field" / "Campo";
	heading = "Heading" / "Título";
	image = "Image" / "Imagen";
	item = "Item" / "Elemento";
	list = "List" / "Lista";
	table = "Table" / "Tabla";
	form = "Form" / "Formulario";
	some_text = "Text" / "Texto";
	part = "Part" / "Parte";
}

/// «Botón «Descargar PDF»».
pub fn pointed(pointed: &Pointed, cx: &App) -> String {
	let kind = match pointed.kind {
		Kind::Button => button(cx),
		Kind::Link => link(cx),
		Kind::Field => field(cx),
		Kind::Heading => heading(cx),
		Kind::Image => image(cx),
		Kind::Item => item(cx),
		Kind::List => list(cx),
		Kind::Table => table(cx),
		Kind::Form => form(cx),
		Kind::Text => some_text(cx),
		Kind::Part => part(cx),
	};
	match (pointed.name.as_str(), language(cx)) {
		("", _) => kind.to_owned(),
		(name, Language::English) => format!("{kind} “{name}”"),
		(name, Language::Spanish) => format!("{kind} «{name}»"),
	}
}
