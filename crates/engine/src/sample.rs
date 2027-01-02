//! The projects, bots and tasks drawn in the design.

pub mod agents;
mod audit;
mod board;
mod bots;
mod browse;
mod english;
mod harness;
mod home;
mod keys;
mod notices;
mod plan;
mod project_code;
mod project_history;
mod project_summary;
mod project_tasks;
pub mod pulls;
mod reach;
mod review;
mod settings;
#[cfg(test)]
mod tests;
mod usage;
mod web;
mod welcome;

pub use audit::{audit, facts};
pub use board::empty_board;
pub use bots::{BotScene, bot_scene, lines};
pub use browse::DrawnCode;
pub use english::in_english;
pub use harness::{harness, harness_talk, harness_talk_after, harnesses, harnesses_after};
pub use home::{ADDED, adds_others, adds_own, available, begins, empty_project, makes_agent};
pub use keys::keys;
pub use notices::inbox;
pub use plan::plan;
pub use project_code::{BRANCH, OPEN, bars, blame, code, content, marks, tree};
pub use project_history::history;
pub use project_summary::{new_project, summary, summary_of};
pub use project_tasks::{first_tasks_page, pull_request, tasks_page};
pub use reach::{calling, looking_for};
pub use review::{BIZUM, note, review, review_of};
pub use settings::{computer, settings};
use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use usage::{accounts, usage};

use crate::{
	Agent, Bot, BotId, BotShape, BotState, Changes, CodeLine, Context, Conversation, Data, Entry,
	Look, Need, Origin, Outcome, PlanStep, Preview, Project, ProjectId, Question, QuestionId,
	Ready, Row, Step, Task, TaskId, TaskState, Work, World, project::Period,
};

pub use usage::{all_at_work, nothing_spent};
pub use web::{flights, payment, pointed, web, web_at, web_over_another};
pub use welcome::{linking, writers};
/// The task open in most screens.
pub const PDF: TaskId = TaskId(1);
pub const AYUDANTE: BotId = BotId(1);
pub const VIGIA: BotId = BotId(3);

/// Its project.
pub const RECETARIO: ProjectId = ProjectId(1);

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

pub fn data(now: SystemTime) -> Data {
	let changes = changes();
	let conversation = conversation(&changes);
	let mut data = Data {
		world: world(now),
		conversations: HashMap::from([(PDF, Arc::new(conversation))]),
		changes: HashMap::from([(PDF, Arc::new(changes))]),
		bots: bots::kept(now),
		computer: Arc::new(computer(now)),
		summaries: [Period::Week, Period::Month, Period::All]
			.map(|period| ((RECETARIO, period), Arc::new(summary_of(period))))
			.into(),
		tasks_pages: HashMap::from([(RECETARIO, Arc::new(tasks_page(now)))]),
		reviews: review::reviews(now),
		usage: usage(),
		accounts: accounts(now),
		agents: agents::sample(now),
		harnesses: harnesses(now),
		harness_talks: HashMap::from([(RECETARIO, Arc::new(harness_talk()))]),
		board: Default::default(),
		available: available(),
		code: browse::code(now),
		files: reach::files(),
		at_hand: HashMap::from([(PDF, Arc::new(reach::at_hand()))]),
		webs: HashMap::new(),
		keys: keys(now),
	};
	board::add(&mut data, now);
	data
}

fn changes() -> Changes {
	serde_json::from_str(include_str!("sample/exportar-pdf.json")).expect("the sample is valid")
}

fn world(now: SystemTime) -> World {
	let ago = |seconds| now - Duration::from_secs(seconds);
	let working = |doing: &str| TaskState::Working {
		doing: doing.into(),
	};
	let mut id = 0;
	let mut project =
		|number: i64, name: &str, look, origin, tasks: Vec<(&str, Agent, TaskState, u64, &str)>| {
			let tasks = tasks
				.into_iter()
				.map(|(title, agent, state, seconds, branch)| {
					id += 1;
					Arc::new(Task {
						id: TaskId(id),
						project: ProjectId(number),
						title: title.into(),
						agent,
						state,
						changed_at: ago(seconds),
						branch: Some(branch.into()),
					})
				});
			let tasks = tasks.collect();
			Arc::new(Project {
				id: ProjectId(number),
				name: name.into(),
				path: format!("/home/ana/{name}").into(),
				look,
				origin,
				missing: false,
				git: true,
				tasks,
			})
		};
	use Agent::{Claude, Codex};
	use TaskState::{Done, Sent, Waiting};
	let projects = vec![
		project(
			1,
			"recetario",
			Look::ALL[0],
			Origin::Own,
			vec![
				(
					"Exportar recetas a PDF",
					Claude,
					Waiting(Need::Review { question: true }),
					2 * MINUTE,
					"exportar-pdf",
				),
				(
					"Buscar por ingrediente",
					Claude,
					working("Escribiendo las pruebas"),
					12 * MINUTE,
					"buscar-ingrediente",
				),
				("Fotos que no cargaban", Codex, Done, DAY, "fotos"),
			],
		),
		project(
			2,
			"tienda",
			Look::ALL[1],
			Origin::Own,
			vec![
				(
					"Pago con Bizum",
					Claude,
					Waiting(Need::Plan),
					9 * MINUTE,
					"bizum",
				),
				(
					"Quitar el carrito viejo",
					Codex,
					working("Buscando quién lo usa"),
					4 * MINUTE,
					"carrito-viejo",
				),
			],
		),
		project(
			3,
			"agenda",
			Look::ALL[2],
			Origin::Own,
			vec![(
				"Importar citas repetidas",
				Claude,
				Waiting(Need::Answer),
				24 * MINUTE,
				"citas-repetidas",
			)],
		),
		project(4, "portfolio", Look::ALL[3], Origin::Own, Vec::new()),
		project(
			5,
			"fechas-js",
			Look::ALL[7],
			Origin::Others,
			vec![(
				"Arreglar el cambio de hora",
				Claude,
				Sent,
				2 * DAY,
				"cambio-de-hora",
			)],
		),
	];
	let bot = |id, name: &str, purpose: &str, shape, color, state, last: &str, seconds, pinned| {
		Arc::new(Bot {
			id: BotId(id),
			name: name.into(),
			purpose: purpose.into(),
			shape,
			color,
			state,
			last: last.into(),
			changed_at: ago(seconds),
			pinned,
		})
	};
	let bots = vec![
		bot(
			1,
			"Ayudante",
			"Lo que le pidas, en cualquier proyecto",
			BotShape::Ball,
			0x8b78ff,
			BotState::News,
			"Hoy te esperan 3 cosas",
			2 * HOUR,
			true,
		),
		bot(
			2,
			"Brújula",
			"Viajes y precios",
			BotShape::Peak,
			0xe3ab2f,
			BotState::News,
			"Lisboa ha bajado a 62 €",
			3 * HOUR,
			false,
		),
		bot(
			3,
			"Vigía",
			"Errores de la tienda",
			BotShape::Hexagon,
			0xee5f9f,
			BotState::Calm,
			"Te aviso si falla el pago",
			3 * MINUTE,
			true,
		),
		bot(
			4,
			"Ojeador",
			"Tareas en proyectos de otros",
			BotShape::Drop,
			0x38a3ea,
			BotState::Working,
			"Leyendo 6 proyectos",
			MINUTE,
			false,
		),
	];
	World {
		projects,
		bots,
		..World::default()
	}
}

fn conversation(changes: &Changes) -> Conversation {
	let person = |text: &str| Entry::Person { text: text.into() };
	let agent = |text: &str| Entry::Agent { text: text.into() };
	let edit = |path: &str, added, removed, seconds| Step::Edit {
		path: path.into(),
		added,
		removed,
		seconds,
	};
	let tests = |text: &str, seconds| Step::Command {
		line: "npm test".into(),
		outcome: Some(Outcome {
			text: text.into(),
			good: true,
		}),
		seconds,
	};
	let done = |text: &str| PlanStep {
		text: text.into(),
		done: true,
	};
	let about = changes.files[0].rows.iter().find_map(|row| match row {
		Row::Line(line) if line.number == 40 => Some(CodeLine {
			path: changes.files[0].path.clone(),
			number: line.number,
			code: line.code.clone(),
		}),
		_ => None,
	});
	let entries = vec![
		person("Quiero descargar cada receta en PDF, con la foto y los pasos numerados"),
		Entry::Work(Work {
			seconds: 31 * MINUTE,
			ended: true,
			files: 4,
			steps: vec![
				Step::Plan {
					steps: vec![
						done("Botón en la página de la receta"),
						done("Hoja de impresión con foto y pasos"),
					],
				},
				edit("src/receta/BotonPdf.tsx", 64, 0, 2.1),
				edit("src/receta/imprimir.css", 66, 12, 3.8),
				tests("139 bien", 39.),
				Step::Stopped {
					line: "git push origin main".into(),
				},
			],
		}),
		agent(
			"Cada receta tiene ya su botón «Descargar PDF». Uso tu hoja de impresión, con la foto y los pasos numerados, sin librerías nuevas.",
		),
		person("¿Y si la receta es larga?"),
		Entry::Work(Work {
			seconds: 7 * MINUTE,
			ended: true,
			files: 2,
			steps: vec![
				edit("src/receta/Pasos.tsx", 17, 5, 2.6),
				edit("src/receta/Receta.tsx", 21, 9, 1.9),
				tests("148 bien", 41.),
			],
		}),
		agent(
			"Sigue en otra hoja, con el título arriba y los pasos numerados desde donde iban. El cocido ocupa dos:",
		),
		Entry::Result {
			name: "cocido.pdf".into(),
			paths: vec!["cocido.pdf".into()],
			previews: vec![
				Preview::Page {
					photo: true,
					lines: vec![92, 84, 90, 70, 88, 60, 90, 74],
				},
				Preview::Page {
					photo: false,
					lines: vec![90, 84, 92, 76, 88, 90, 52],
				},
			],
		},
		Entry::Question(Question {
			id: QuestionId(1),
			text: "Si la receta no tiene foto, aquí queda un hueco en blanco. ¿Lo quito?".into(),
			options: vec!["Quítalo".into(), "Déjalo así".into()],
			details: Vec::new(),
			about,
			answer: None,
		}),
	];
	Conversation {
		entries: entries.into_iter().map(Arc::new).collect(),
		model: "Opus 5.6".into(),
		context: Context {
			used: 76_000,
			total: 200_000,
		},
		ready: Some(Ready {
			files: 6,
			added: 214,
			removed: 31,
			unchecked: 2,
		}),
	}
}
