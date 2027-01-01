//! The list of tasks of `recetario`, besides the open ones of the sample's world.

use std::time::{Duration, SystemTime};

use crate::{
	Agent, TaskId,
	forge::{self, CheckState, Merging, PullRequest, State},
	project::{ClosedTask, Closing, Lines, MissingKey, TasksPage},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The pull request of «Fotos que no cargaban», merged a day ago.
pub fn pull_request() -> PullRequest {
	let url = "https://github.com/ana/recetario/pull/12";
	PullRequest {
		number: 12,
		url: url.into(),
		title: "Reintenta la foto si falla la primera vez".into(),
		state: State::Merged {
			at: SystemTime::now() - DAY,
		},
		base: "main".into(),
		head: "3".repeat(40),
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

pub fn tasks_page() -> TasksPage {
	let now = SystemTime::now();
	let lines = |added, removed| Lines { added, removed };
	let closed = |id, title: &str, agent, how, days, added, removed| ClosedTask {
		task: TaskId(id),
		title: title.into(),
		agent,
		how,
		at: now - DAY * days,
		lines: lines(added, removed),
	};
	use Agent::{Claude, Codex};
	use Closing::{ByItself, ByPerson, Discarded};
	TasksPage {
		changed: vec![
			(TaskId(1), lines(214, 31)),
			(TaskId(2), lines(96, 4)),
			(TaskId(3), lines(12, 7)),
		],
		closing: vec![(TaskId(3), forge::closes_at(now - DAY))],
		closed: vec![
			closed(
				103,
				"Unidades en los ingredientes",
				Claude,
				ByItself,
				5,
				88,
				20,
			),
			closed(102, "Modo oscuro", Claude, Discarded, 6, 140, 66),
			closed(
				101,
				"La lista de la compra suma cantidades",
				Claude,
				ByItself,
				6,
				73,
				14,
			),
			closed(
				105,
				"Ordenar las recetas por tiempo",
				Claude,
				ByPerson,
				7,
				39,
				6,
			),
			closed(
				104,
				"Fotos más pequeñas en la lista",
				Codex,
				ByPerson,
				9,
				24,
				11,
			),
			closed(
				106,
				"Buscar recetas por nombre",
				Claude,
				ByPerson,
				11,
				118,
				9,
			),
		],
		closed_count: 13,
		missing_keys: vec![MissingKey {
			name: "MAPAS_API".into(),
			why: "Sin ella no sale el mapa de las tiendas".into(),
		}],
	}
}
