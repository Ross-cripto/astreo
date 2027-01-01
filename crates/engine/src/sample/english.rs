//! The example for who reads English. Its code, files and branches stay as they are.

use std::sync::Arc;

use super::PDF;
use crate::{Data, Entry, TaskState, limits::Name};

const WORDS: [(&str, &str); 66] = [
	("recetario", "recipes"),
	("tienda", "shop"),
	("agenda", "calendar"),
	("portfolio", "portfolio"),
	("fechas-js", "dates-js"),
	("Exportar recetas a PDF", "Export recipes to PDF"),
	("Buscar por ingrediente", "Search by ingredient"),
	("Escribiendo las pruebas", "Writing the tests"),
	("Fotos que no cargaban", "Photos that didn’t load"),
	("Pago con Bizum", "Pay with Bizum"),
	("Quitar el carrito viejo", "Remove the old cart"),
	("Buscando quién lo usa", "Finding who uses it"),
	("Importar citas repetidas", "Import repeating events"),
	("Arreglar el cambio de hora", "Fix daylight saving time"),
	("Ayudante", "Helper"),
	(
		"Lo que le pidas, en cualquier proyecto",
		"What you ask for, in any project",
	),
	("Hoy te esperan 3 cosas", "3 things wait for you"),
	("Brújula", "Compass"),
	("Viajes y precios", "Trips and prices"),
	("Lisboa ha bajado a 62 €", "Lisbon is down to €62"),
	("Vigía", "Lookout"),
	("Errores de la tienda", "Errors in the shop"),
	("Te aviso si falla el pago", "I’ll say if a payment fails"),
	("Ojeador", "Scout"),
	(
		"Tareas en proyectos de otros",
		"Tasks in other people’s projects",
	),
	("Leyendo 6 proyectos", "Reading 6 projects"),
	(
		"Quiero descargar cada receta en PDF, con la foto y los pasos numerados",
		"I want to download each recipe as a PDF, with its photo and numbered steps",
	),
	(
		"Cada receta tiene ya su botón «Descargar PDF». Uso tu hoja de impresión, con la foto y los pasos numerados, sin librerías nuevas.",
		"Every recipe now has its “Download PDF” button. I use your print sheet, with the photo and numbered steps, and no new libraries.",
	),
	("¿Y si la receta es larga?", "What if the recipe is long?"),
	(
		"Sigue en otra hoja, con el título arriba y los pasos numerados desde donde iban. El cocido ocupa dos:",
		"It goes on to another page, with the title on top and the steps numbered from where they were. The stew takes two:",
	),
	("cocido.pdf", "stew.pdf"),
	(
		"Si la receta no tiene foto, aquí queda un hueco en blanco. ¿Lo quito?",
		"If the recipe has no photo, this leaves a blank space. Shall I remove it?",
	),
	("Quítalo", "Remove it"),
	("Déjalo así", "Leave it"),
	(
		"He leído recetario. ¿Qué te daría rabia que pasara?",
		"I’ve read recipes. What would you hate to see happen?",
	),
	(
		"Que toque las recetas guardadas",
		"That it touches the saved recipes",
	),
	(
		"Las recetas guardadas no se tocan",
		"Saved recipes are not touched",
	),
	(
		"Y que luego no haya quien lea el código. Ninguna función de más de 40 líneas",
		"And that nobody can read the code later. No function over 40 lines",
	),
	(
		"Funciones de menos de 40 líneas",
		"Functions under 40 lines",
	),
	(
		"Hay tres sitios con letra de 11 px. ¿Pongo 13 como mínimo?",
		"There are three places with 11 px type. Shall I make 13 the smallest?",
	),
	("Solo tus colores", "Only your colors"),
	(
		"Solo tu letra, en cinco tamaños",
		"Only your typeface, in five sizes",
	),
	("Nada se sale en un móvil", "Nothing overflows on a phone"),
	("Se puede usar sin ratón", "Works without a mouse"),
	("Archivos de menos de 300 líneas", "Files under 300 lines"),
	("el mayor, 214", "the longest, 214"),
	("Nada de código repetido", "No repeated code"),
	("Sin librerías nuevas", "No new libraries"),
	("hay 11", "there are 11"),
	("la mayor, 31", "the longest one, 31"),
	("Sin nombres de una letra", "No one-letter names"),
	("Nada de código comentado", "No commented-out code"),
	(
		"Nada termina con pruebas en rojo",
		"Nothing ends with failing tests",
	),
	("42 en verde", "42 passing"),
	("Interfaz", "Interface"),
	("Revisor", "Reviewer"),
	("Seguridad", "Security"),
	("Lectura", "Reading"),
	("Datos", "Data"),
	("STRIPE_CLAVE", "STRIPE_KEY"),
	("CORREO_CLAVE", "MAIL_KEY"),
	("MAPAS_CLAVE", "MAPS_KEY"),
	("BIZUM_CLAVE", "BIZUM_KEY"),
	("FOTOS_CLAVE", "PHOTOS_KEY"),
	("DATOS_CLAVE", "DATA_KEY"),
	("CALENDARIO_CLAVE", "CALENDAR_KEY"),
];

pub fn in_english(mut data: Data) -> Data {
	each_text(&mut data, |text| {
		if let Some((_, english)) = WORDS.iter().find(|(spanish, _)| spanish == text) {
			*text = (*english).into();
		}
	});
	data
}

/// What people read of the example without opening anything: of the conversations, the one in front.
fn each_text(data: &mut Data, mut change: impl FnMut(&mut String)) {
	for project in &mut data.world.projects {
		let project = Arc::make_mut(project);
		change(&mut project.name);
		for task in &mut project.tasks {
			let task = Arc::make_mut(task);
			change(&mut task.title);
			if let TaskState::Working { doing } = &mut task.state {
				change(doing);
			}
		}
	}
	for bot in &mut data.world.bots {
		let bot = Arc::make_mut(bot);
		change(&mut bot.name);
		change(&mut bot.purpose);
		change(&mut bot.last);
	}
	for key in &mut data.keys.keys {
		change(&mut key.name);
	}
	for asked in &mut data.keys.asked {
		change(&mut asked.name);
	}
	for guardrail in data.harnesses.own.values_mut().flatten().flatten() {
		if let Name::Own(name) = &mut guardrail.name {
			change(name);
		}
		guardrail.now.iter_mut().for_each(&mut change);
	}
	if let Ok(harness) = &mut data.harnesses.everywhere {
		for reviewer in &mut harness.reviewers {
			change(&mut reviewer.name);
		}
	}
	let in_front = data.conversations.get_mut(&PDF);
	for conversation in in_front.into_iter().chain(data.harness_talks.values_mut()) {
		for entry in &mut Arc::make_mut(conversation).entries {
			match Arc::make_mut(entry) {
				Entry::Person { text } | Entry::Agent { text } => change(text),
				Entry::Result { name, .. } | Entry::Guardrail { name, .. } => change(name),
				Entry::Question(question) => {
					change(&mut question.text);
					question.options.iter_mut().for_each(&mut change);
				}
				Entry::Work(_) | Entry::Files { .. } | Entry::Proposal(_) => {}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::time::SystemTime;

	use super::*;

	#[test]
	fn all_of_the_example_is_in_english_too() {
		let mut data = super::super::data(SystemTime::now());
		each_text(&mut data, |text| {
			assert!(
				WORDS.iter().any(|(spanish, _)| spanish == text),
				"{text} has no English"
			);
		});
		let english = in_english(data);
		assert_eq!(english.world.projects[0].name, "recipes");
	}
}
