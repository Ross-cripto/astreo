//! The list of tasks of `recetario`, besides the open ones of the sample's world.

use std::time::{Duration, SystemTime};

use crate::{
	Agent, TaskId,
	forge::{self, CheckState, Merging, PullRequest, State},
	project::{ClosedTask, Closing, Lines, MissingKey, Model, TasksPage},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The pull request of «Fotos que no cargaban», merged a day ago.
pub fn pull_request(now: SystemTime) -> PullRequest {
	let url = "https://github.com/ana/recetario/pull/12";
	PullRequest {
		number: 12,
		url: url.into(),
		title: "Reintenta la foto si falla la primera vez".into(),
		state: State::Merged { at: now - DAY },
		base: "main".into(),
		head: "3".repeat(40),
		merge_commit: None,
		merging: Merging::Unknown,
		checks: vec![forge::Check {
			name: "test".into(),
			group: Some("CI".into()),
			state: CheckState::Passed,
			url: Some(format!("{url}/checks")),
		}],
		more_checks: false,
		reviews: Vec::new(),
		decision: None,
		to_answer: Vec::new(),
	}
}

pub fn tasks_page(now: SystemTime) -> TasksPage {
	let lines = |added, removed| Lines { added, removed };
	use Agent::{Claude, Codex};
	use Closing::{ByItself, ByPerson, Discarded};
	#[rustfmt::skip]
	let closed = [
		(103, "Unidades en los ingredientes", Claude, ByItself, 5, 88, 20),
		(102, "Modo oscuro", Claude, Discarded, 6, 140, 66),
		(101, "La lista de la compra suma cantidades", Claude, ByItself, 6, 73, 14),
		(105, "Ordenar las recetas por tiempo", Claude, ByPerson, 7, 39, 6),
		(104, "Fotos más pequeñas en la lista", Codex, ByPerson, 9, 24, 11),
		(106, "Buscar recetas por nombre", Claude, ByPerson, 11, 118, 9),
		(107, "Librerías al día", Claude, ByItself, 12, 31, 28),
		(108, "Guardar favoritas", Claude, ByItself, 13, 64, 3),
		(109, "Compartir una receta", Claude, ByPerson, 15, 47, 5),
		(110, "Ordenar los ingredientes", Claude, ByPerson, 17, 22, 8),
		(111, "Corregir el pie de página", Claude, ByItself, 20, 4, 4),
		(112, "Traducir al inglés", Codex, Discarded, 34, 0, 0),
		(113, "La primera receta", Claude, ByPerson, 41, 312, 0),
	];
	TasksPage {
		changed: vec![
			(TaskId(1), lines(214, 31)),
			(TaskId(2), lines(96, 4)),
			(TaskId(3), lines(12, 7)),
		],
		pull_requests: vec![(TaskId(3), pull_request(now))],
		no_forge: None,
		closed: closed
			.into_iter()
			.map(|(id, title, agent, how, days, added, removed)| ClosedTask {
				task: TaskId(id),
				title: title.into(),
				agent,
				how,
				at: now - DAY * days,
				lines: Some(lines(added, removed)),
			})
			.collect(),
		missing_keys: vec![MissingKey {
			name: "MAPAS_API".into(),
			why: "Sin ella no sale el mapa de las tiendas".into(),
		}],
		copies: Some("main".into()),
		models: vec![
			Model {
				agent: Claude,
				name: "Opus 5.6".into(),
			},
			Model {
				agent: Codex,
				name: String::new(),
			},
		],
		first_steps: Vec::new(),
	}
}

/// The page of a project that was just made by talking.
pub fn first_tasks_page() -> TasksPage {
	let steps = [
		"Una primera versión, para verla ya",
		"Apuntar un riego con un toque",
		"Avisarme cuando toque regar",
	];
	TasksPage {
		first_steps: steps.map(Into::into).into(),
		..TasksPage::default()
	}
}
