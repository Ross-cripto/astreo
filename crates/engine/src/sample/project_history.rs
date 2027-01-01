//! The history of `recetario`. The drawing was made on a Thursday, so the days are told as days
//! ago, to fall in the same groups on any day.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use chrono::{DateTime, Days, Local, NaiveTime, TimeZone};

use crate::{
	Agent,
	project::{Commit, FileStat, Page},
};

fn at(now: SystemTime, days_ago: u64, hour: u32, minute: u32) -> SystemTime {
	let day = DateTime::<Local>::from(now).date_naive() - Days::new(days_ago);
	let time = NaiveTime::from_hms_opt(hour, minute, 0).expect("a time of day");
	// An hour that the change of time skips has no moment.
	Local
		.from_local_datetime(&day.and_time(time))
		.earliest()
		.map_or(now, SystemTime::from)
}

/// The commits, and by the id of each that a task made, the task's title and its agent. The others
/// are the person's.
pub fn history(now: SystemTime) -> (Page, HashMap<String, (&'static str, Agent)>) {
	use Agent::{Claude, Codex};
	let at = |days_ago, hour, minute| at(now, days_ago, hour, minute);
	let ago = |minutes: u64| now - Duration::from_secs(minutes * 60);
	let pdf = Some(("Exportar recetas a PDF", Claude));
	let photos = Some(("Fotos que no cargaban", Codex));
	let commits = [
		("Reparte las recetas largas en varias hojas", pdf, ago(2)),
		("Añade el botón de PDF y la hoja de impresión", pdf, ago(31)),
		(
			"Reintenta la foto si falla la primera vez",
			photos,
			at(1, 16, 40),
		),
		("Avisa cuando una foto ya no existe", photos, at(1, 16, 12)),
		(
			"Actualiza las librerías",
			Some(("Librerías al día", Claude)),
			at(3, 12, 0),
		),
		("Pone unidades en los ingredientes", None, at(3, 10, 0)),
		(
			"Suma las cantidades de la compra",
			Some(("Lista de la compra", Claude)),
			at(5, 12, 0),
		),
		(
			"Ordena las recetas por tiempo",
			Some(("Ordenar por tiempo", Claude)),
			at(7, 12, 0),
		),
		("Quita el pie de página viejo", None, at(8, 12, 0)),
		(
			"Reduce las fotos de la lista",
			Some(("Fotos más pequeñas en la lista", Codex)),
			at(9, 12, 0),
		),
		(
			"Añade el buscador",
			Some(("Buscar recetas por nombre", Claude)),
			at(11, 12, 0),
		),
		("Primera versión", None, at(13, 12, 0)),
	];
	let stat = |path: &str, added, removed| FileStat {
		path: path.into(),
		from: None,
		added: Some(added),
		removed: Some(removed),
	};
	let mut tasks = HashMap::new();
	let commits = commits
		.into_iter()
		.enumerate()
		.map(|(place, (summary, task, when))| {
			let id = format!("{:040x}", 0xa57e0 - place);
			if let Some(task) = task {
				tasks.insert(id.clone(), task);
			}
			// Only the selected one shows its files.
			let files = if place == 0 {
				vec![
					stat("src/receta/Pasos.tsx", 17, 5),
					stat("src/receta/Receta.tsx", 8, 2),
					stat("src/receta/imprimir.css", 22, 0),
					stat("pruebas/Receta.test.tsx", 21, 5),
				]
			} else {
				Vec::new()
			};
			Arc::new(Commit {
				id,
				parents: Vec::new(),
				author: "Ana".into(),
				email: "ana".into(),
				when,
				summary: summary.into(),
				body: String::new(),
				files,
			})
		})
		.collect();
	(
		Page {
			commits,
			next: None,
		},
		tasks,
	)
}

#[cfg(test)]
mod tests {
	use crate::sample;

	#[test]
	fn the_figures_of_the_drawing_add_up() {
		let summary = sample::summary();
		let days = |pick: fn(&crate::project::DayTotals) -> u64| {
			summary.days.iter().map(pick).sum::<u64>()
		};
		assert_eq!(days(|day| day.added), summary.added);
		assert_eq!(days(|day| day.removed), summary.removed);
		assert_eq!(
			days(|day| day.tokens.iter().map(|agent| agent.tokens).sum()),
			summary.total_tokens()
		);
		let by_task: u64 = summary.by_task.iter().map(|task| task.tokens).sum();
		assert_eq!(by_task, summary.total_tokens());
		let now = std::time::SystemTime::now();
		assert_eq!(sample::blame(now).lines.len(), sample::code().len());
	}
}
