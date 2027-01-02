//! The example for who reads English. Its code, files and branches stay as they are.

use std::sync::Arc;

use super::{PDF, VIGIA};
use crate::{
	Data, Entry, Part, TaskState, Written,
	audit::What,
	bots::{self, Inside, Piece, Talk},
	limits::Name,
};

const WORDS: [(&str, &str); 117] = [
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
	(
		"Descargar cada receta en PDF, con la foto y los pasos numerados",
		"Download each recipe as a PDF, with the photo and numbered steps",
	),
	("Botón", "Button"),
	(
		"«Descargar PDF» en la receta",
		"“Download PDF” on the recipe",
	),
	("Hoja de impresión", "Print sheet"),
	("con la foto y los pasos", "with the photo and the steps"),
	("Recetas largas", "Long recipes"),
	("siguen en otra hoja", "go on to another page"),
	("Sin librería nueva", "No new library"),
	(
		"tu hoja de impresión ya hacía casi todo",
		"your print sheet already did most of it",
	),
	("12 pasos por hoja", "12 steps per page"),
	("lo que cabe con letra normal", "what fits at a normal size"),
	("3 recetas en PDF", "3 recipes as PDF"),
	("abiertas y leídas", "opened and read"),
	("Recetas sin foto", "Recipes without a photo"),
	(
		"quedaría un hueco en blanco",
		"there would be a blank space",
	),
	("Papel A5", "A5 paper"),
	("solo se probó en A4", "only tried on A4"),
	("¿Algo raro esta noche?", "Anything odd last night?"),
	(
		"Un error nuevo. Sale del carrito viejo, el que ya se está quitando.",
		"One new error. It comes from the old cart, the one already being removed.",
	),
	(
		"Al abrir un carrito vacío falta el total",
		"An empty cart opens without its total",
	),
	(
		"4 veces desde las 23:10, a 3 personas",
		"4 times since 23:10, to 3 people",
	),
	(
		"¿Y el correo de aviso, sigue lento?",
		"And the notice email, still slow?",
	),
	(
		"Sigue lento, unos 12 segundos. He preguntado a Ojeador si nos pasa solo a nosotros.",
		"Still slow, about 12 seconds. I asked Scout whether it’s only us.",
	),
	("Mandó 42 correos de prueba", "Sent 42 test emails"),
	("Sacó la media", "Worked out the average"),
	(
		"¿Conoces envíos lentos con la librería del correo, la 4.2.0?",
		"Have you seen slow sending with the email library, 4.2.0?",
	),
	(
		"Sí, es un fallo suyo: abre una conexión por cada correo. Lo arreglaron ayer en la 4.2.1.",
		"Yes, it’s their bug: it opens a connection for each email. They fixed it yesterday in 4.2.1.",
	),
	(
		"Es de la librería y ya está arreglado en la 4.2.1. ¿Abro una tarea para subirla?",
		"It’s the library, and 4.2.1 already fixes it. Shall I open a task to update it?",
	),
	("Abrir la tarea", "Open the task"),
	("Ahora no", "Not now"),
	(
		"Que la tienda no falle sin que te enteres",
		"The shop never fails without you knowing",
	),
	("Leer los registros de la tienda", "Read the shop’s logs"),
	("Hacer pedidos de prueba", "Place test orders"),
	("Medir el correo de aviso", "Time the notice email"),
	("Abrir tareas en tienda", "Open tasks in shop"),
	("Cambiar el código", "Change the code"),
	("Escribir a tus clientes", "Write to your customers"),
	("Lo que tarda el pago", "How long paying takes"),
	("Errores de la noche", "Errors of the night"),
	("Avisar si falla el pago", "Say if a payment fails"),
	("Copiar la base de datos", "Copy the database"),
	(
		"El fallo de la librería del correo",
		"The email library’s bug",
	),
	("STRIPE_CLAVE", "STRIPE_KEY"),
	("CORREO_CLAVE", "MAIL_KEY"),
	("MAPAS_CLAVE", "MAPS_KEY"),
	("BIZUM_CLAVE", "BIZUM_KEY"),
	("FOTOS_CLAVE", "PHOTOS_KEY"),
	("DATOS_CLAVE", "DATA_KEY"),
	("CALENDARIO_CLAVE", "CALENDAR_KEY"),
	(
		"Los precios siempre con dos decimales",
		"Prices always with two decimals",
	),
	("Los pedidos no se borran", "Orders are never deleted"),
	("Los clientes no se tocan", "Customers are not touched"),
	("El pago se prueba entero", "Payment is tested end to end"),
	(
		"Ninguna tarjeta en los registros",
		"No card numbers in the logs",
	),
	("La semana empieza en lunes", "The week starts on Monday"),
	(
		"Las citas pasadas no se tocan",
		"Past events are not touched",
	),
	("Sin librerías", "No libraries"),
	(
		"Cada función tiene su prueba",
		"Every function has its test",
	),
];

pub fn in_english(mut data: Data) -> Data {
	each_text(&mut data, |text| {
		if let Some((_, english)) = WORDS.iter().find(|(spanish, _)| spanish == text) {
			*text = (*english).into();
		}
	});
	data
}

/// What people read of the example without opening anything: of the conversations, the one in front
/// and the one of the bot that the tour stops at.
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
	if let Some(inside) = data.bots.insides.get_mut(&VIGIA) {
		each_inside(Arc::make_mut(inside), &mut change);
	}
	if let Some(talk) = data.bots.talks.get_mut(&VIGIA) {
		each_said(Arc::make_mut(talk), &mut change);
	}
	if let Some(review) = data.reviews.get_mut(&PDF) {
		change(&mut review.facts.asked);
		for fact in &mut review.facts.log {
			let What::HandedIn(told) = &mut fact.what else {
				continue;
			};
			let told = Arc::make_mut(told);
			change(&mut told.asked);
			for note in &mut told.changed {
				change(&mut note.what);
				change(&mut note.detail);
			}
			for note in told.decided.iter_mut().chain(&mut told.unchecked) {
				change(&mut note.what);
				change(&mut note.detail);
			}
			for claim in &mut told.checked {
				change(&mut claim.what);
				change(&mut claim.detail);
			}
		}
	}
	let in_front = data.conversations.get_mut(&PDF);
	for conversation in in_front.into_iter().chain(data.harness_talks.values_mut()) {
		for entry in &mut Arc::make_mut(conversation).entries {
			match Arc::make_mut(entry) {
				Entry::Person { text } => change_written(text, &mut change),
				Entry::Agent { text } => change(text),
				Entry::Result { name, .. } | Entry::Guardrail { name, .. } => change(name),
				Entry::Question(question) => {
					change(&mut question.text);
					question.options.iter_mut().for_each(&mut change);
				}
				Entry::Work(_)
				| Entry::Files { .. }
				| Entry::Called(_)
				| Entry::Remembered { .. } => {}
			}
		}
	}
}

fn change_written(written: &mut Written, change: &mut impl FnMut(&mut String)) {
	let mut parts = written.parts().to_vec();
	for part in &mut parts {
		if let Part::Text(text) = part {
			change(text);
		}
	}
	*written = Written::new(parts);
}

fn each_inside(inside: &mut Inside, change: &mut impl FnMut(&mut String)) {
	change(&mut inside.purpose);
	for ability in &mut inside.abilities {
		change(&mut ability.text);
		change(&mut ability.only);
	}
	for job in &mut inside.jobs {
		change(&mut Arc::make_mut(job).name);
	}
	for friend in &mut inside.friends {
		change(&mut friend.about);
	}
}

fn each_said(talk: &mut Talk, change: &mut impl FnMut(&mut String)) {
	for said in &mut talk.said {
		let pieces = match &mut Arc::make_mut(said).what {
			bots::What::Person { text, .. } => {
				change_written(text, change);
				continue;
			}
			bots::What::Bot { pieces } => pieces,
		};
		for piece in pieces {
			match Arc::make_mut(piece) {
				Piece::Text(text) => change(text),
				Piece::Steps(steps) => {
					for did in &mut steps.did {
						change(&mut did.text);
					}
				}
				Piece::Asked(asked) => {
					for (_, text) in &mut asked.said {
						change(text);
					}
				}
				Piece::Finding(finding) => {
					change(&mut finding.title);
					change(&mut finding.detail);
				}
				Piece::Question(question) => question.options.iter_mut().for_each(&mut *change),
				_ => {}
			}
		}
	}
}

#[cfg(all(test, feature = "sample"))]
mod tests {
	use std::time::SystemTime;

	use super::*;

	#[test]
	fn all_of_the_example_is_in_english_too() {
		let mut data = crate::sample::data(SystemTime::now());
		each_text(&mut data, |text| {
			assert!(
				text.is_empty() || WORDS.iter().any(|(spanish, _)| spanish == text),
				"{text} has no English"
			);
		});
		let english = in_english(data);
		assert_eq!(english.world.projects[0].name, "recipes");
	}
}
