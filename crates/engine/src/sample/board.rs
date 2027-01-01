//! What the board and the tasks side by side show in their drawings.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
	Agent, Asked, Board, BotId, BotState, BotTask, Card, Changed, Changes, ClosedTask, CodeText,
	Context, Conversation, Data, Entry, Fate, FileChange, PlanStep, ProjectId, Proposal,
	ProposedStep, Question, QuestionId, SideBySide, Span, Step, Task, TaskId, TaskState, Token,
	Work, World,
};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

const SEARCH: TaskId = TaskId(2);
const PHOTOS: TaskId = TaskId(3);
const BIZUM: TaskId = TaskId(4);
const CART: TaskId = TaskId(5);
const EVENTS: TaskId = TaskId(6);

pub(super) fn add(data: &mut Data, now: SystemTime) {
	name_branches(&mut data.world);
	let changed = |added, removed, files| {
		Some(Changed {
			added,
			removed,
			files,
		})
	};
	let note = |text: &str| Some(text.to_owned());
	let cards = [
		(
			super::PDF,
			Card {
				unchecked: Some(2),
				changed: changed(214, 31, Some(6)),
				tests: Some(148),
				can_open: true,
				..Card::default()
			},
		),
		(
			BIZUM,
			Card {
				plan: Some(Some("Toca pagos".into())),
				..Card::default()
			},
		),
		(
			EVENTS,
			Card {
				question: Some(Asked {
					id: QuestionId(2),
					text: "¿Una cita repetida se borra entera o solo ese día?".into(),
					options: vec!["Entera".into(), "Solo ese día".into()],
				}),
				..Card::default()
			},
		),
		(
			SEARCH,
			Card {
				note: note("Escribiendo las pruebas de la búsqueda con tildes"),
				changed: changed(96, 4, None),
				progress: Some((3, 5)),
				..Card::default()
			},
		),
		(
			CART,
			Card {
				note: note("Buscando quién usa todavía el carrito"),
				progress: Some((0, 4)),
				..Card::default()
			},
		),
		(
			PHOTOS,
			Card {
				changed: changed(12, 7, Some(2)),
				merged: true,
				..Card::default()
			},
		),
	];
	data.board.cards = cards
		.into_iter()
		.filter_map(|(id, card)| {
			let state = data.world.task(id)?.state.clone();
			Some((id, (state, Arc::new(card))))
		})
		.collect();
	data.board.closed = closed(now);
	data.board.bot_tasks = bot_tasks(now);
	data.board.side = SideBySide {
		tasks: vec![SEARCH, BIZUM, EVENTS],
		focused: Some(BIZUM),
		one_at_a_time: false,
	};
	data.conversations.insert(SEARCH, Arc::new(search()));
	data.conversations.insert(BIZUM, Arc::new(bizum()));
	data.conversations.insert(EVENTS, Arc::new(events()));
	let file = |path: &str| {
		Arc::new(FileChange {
			path: path.into(),
			added: 24,
			removed: 1,
			read: false,
			rows: Vec::new(),
			fate: Fate::Modified,
			unshown: None,
			version: 0,
		})
	};
	let files = [
		"src/datos/buscar.ts",
		"src/Lista.tsx",
		"src/Buscador.tsx",
		"pruebas/buscar.test.ts",
	];
	data.changes.insert(
		SEARCH,
		Arc::new(Changes {
			files: files.into_iter().map(file).collect(),
		}),
	);
}

fn name_branches(world: &mut World) {
	let names = [
		(PHOTOS, "arreglar-fotos"),
		(BIZUM, "pago-bizum"),
		(CART, "quitar-carrito"),
	];
	for project in &mut world.projects {
		for task in &mut Arc::make_mut(project).tasks {
			if let Some((_, branch)) = names.iter().find(|(id, _)| *id == task.id) {
				Arc::make_mut(task).branch = Some((*branch).into());
			}
		}
	}
}

/// The last Monday that is not yesterday nor today.
fn monday_before(now: SystemTime) -> SystemTime {
	let mut back = days_since_monday(now);
	if back < 2 {
		back += 7;
	}
	now - Duration::from_secs(u64::from(back) * DAY)
}

fn days_since_monday(now: SystemTime) -> u32 {
	let days = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / DAY;
	// 1970 began on a Thursday.
	((days + 3) % 7) as u32
}

fn closed(now: SystemTime) -> Vec<ClosedTask> {
	let task =
		|id, project, title: &str, agent, branch: &str, at, added, removed, files| ClosedTask {
			task: Arc::new(Task {
				id: TaskId(id),
				project: ProjectId(project),
				title: title.into(),
				agent,
				state: TaskState::Done,
				changed_at: at,
				branch: Some(branch.into()),
			}),
			at,
			card: Arc::new(Card {
				changed: Some(Changed {
					added,
					removed,
					files: Some(files),
				}),
				merged: true,
				..Card::default()
			}),
		};
	vec![
		task(
			101,
			3,
			"Recordatorio por correo",
			Agent::Claude,
			"recordatorio",
			now - Duration::from_secs(DAY),
			140,
			22,
			5,
		),
		task(
			102,
			2,
			"Precio con decimales",
			Agent::Codex,
			"decimales",
			monday_before(now),
			31,
			18,
			4,
		),
		task(
			103,
			1,
			"Imprimir sin cortar las fotos",
			Agent::Claude,
			"imprimir-fotos",
			now - Duration::from_secs(20 * DAY),
			18,
			6,
			2,
		),
	]
}

/// `now` is eleven in the morning.
fn bot_tasks(now: SystemTime) -> Vec<BotTask> {
	let to_monday = 7 - days_since_monday(now);
	vec![
		BotTask {
			bot: BotId(1),
			project: Some(ProjectId(1)),
			title: "Actualizar librerías".into(),
			at: now + Duration::from_secs(u64::from(to_monday) * DAY - 2 * HOUR),
			note: "Ayudante, cada lunes. La última abrió un PR sin fallos.".into(),
		},
		BotTask {
			bot: BotId(3),
			project: Some(ProjectId(2)),
			title: "Mirar errores de la tienda".into(),
			at: now + Duration::from_secs(9 * HOUR),
			note: "Vigía, cada día. Solo avisa si hay algo nuevo.".into(),
		},
	]
}

/// The world and the board of someone with no task left, as in the drawing of the empty board.
pub fn empty_board(now: SystemTime) -> (World, Board) {
	let mut world = super::world(now);
	world.projects.truncate(3);
	for project in &mut world.projects {
		Arc::make_mut(project).tasks.clear();
	}
	world.bots.truncate(1);
	for bot in &mut world.bots {
		let bot = Arc::make_mut(bot);
		bot.state = BotState::Calm;
		bot.last = "Hoy no te espera nada".into();
	}
	let board = Board {
		closed: closed(now),
		cards: HashMap::new(),
		..Board::default()
	};
	(world, board)
}

fn person(text: &str) -> Entry {
	Entry::Person { text: text.into() }
}

fn agent(text: &str) -> Entry {
	Entry::Agent { text: text.into() }
}

fn conversation(entries: Vec<Entry>) -> Conversation {
	Conversation {
		entries: entries.into_iter().map(Arc::new).collect(),
		model: "Opus 5.6".into(),
		context: Context {
			used: 42_000,
			total: 200_000,
		},
		ready: None,
	}
}

/// A line of code from its pieces, each with what it is.
fn code(pieces: &[(&str, Option<Token>)]) -> CodeText {
	let mut text = String::new();
	let mut spans = Vec::new();
	for (piece, token) in pieces {
		let start = text.len() as u32;
		text.push_str(piece);
		if let Some(token) = *token {
			spans.push(Span {
				start,
				end: text.len() as u32,
				token,
			});
		}
	}
	CodeText {
		text: text.into(),
		spans,
	}
}

fn search() -> Conversation {
	use Token::{Function as F, Keyword as K, Punctuation as P, String as S};
	let step = |text: &str, done| PlanStep {
		text: text.into(),
		done,
	};
	let edit = |path: &str, added, removed, seconds| Step::Edit {
		path: path.into(),
		added,
		removed,
		seconds,
	};
	let lines = vec![
		(
			22,
			code(&[
				("test", Some(F)),
				("(", Some(P)),
				("\"encuentra plurales\"", Some(S)),
				(",", Some(P)),
				(" ", None),
				("()", Some(P)),
				(" ", None),
				("=>", Some(P)),
				(" ", None),
				("{", Some(P)),
			]),
		),
		(
			23,
			code(&[
				("  ", None),
				("const", Some(K)),
				(" r ", None),
				("=", Some(P)),
				(" ", None),
				("buscar", Some(F)),
				("(", Some(P)),
				("recetas", None),
				(",", Some(P)),
				(" ", None),
				("\"tomate\"", Some(S)),
				(");", Some(P)),
			]),
		),
		(
			24,
			code(&[
				("  ", None),
				("expect", Some(F)),
				("(", Some(P)),
				("r", None),
				(".", Some(P)),
				("map", Some(F)),
				("((", Some(P)),
				("x", None),
				(")", Some(P)),
				(" ", None),
				("=>", Some(P)),
				(" x", None),
				(".", Some(P)),
				("titulo", None),
				("))", Some(P)),
			]),
		),
		(
			25,
			code(&[
				("    ", None),
				(".", Some(P)),
				("toEqual", Some(F)),
				("([", Some(P)),
				("\"Gazpacho\"", Some(S)),
				(",", Some(P)),
				(" ", None),
				("\"Pisto\"", Some(S)),
				("]);", Some(P)),
			]),
		),
		(26, code(&[("});", Some(P))])),
	];
	conversation(vec![
		person("Poder buscar por ingrediente: «tomate» y que salgan todas las que llevan tomate"),
		agent(
			"Busco en la lista de ingredientes de cada receta, sin distinguir tildes ni mayúsculas. Es un cambio pequeño, así que empiezo ya.",
		),
		Entry::Work(Work {
			seconds: 0,
			files: 2,
			steps: vec![Step::Plan {
				steps: vec![
					step("Buscar en los ingredientes", true),
					step("Ignorar tildes y mayúsculas", true),
					step("Marcar en qué ingrediente coincide", true),
					step("Pruebas con tildes y plurales", false),
					step("Probarlo en el móvil", false),
				],
			}],
		}),
		Entry::Work(Work {
			seconds: 0,
			files: 2,
			steps: vec![
				Step::Search {
					query: "ingredientes".into(),
					places: 9,
					files: 4,
					seconds: 0.2,
				},
				edit("src/datos/buscar.ts", 41, 2, 1.8),
				edit("src/Lista.tsx", 19, 2, 2.4),
				Step::Tests {
					line: "npm test buscar".into(),
					passed: 11,
					failed: 1,
					seconds: 2.,
				},
			],
		}),
		agent(
			"«Pimentón» también salía al buscar «pimento». Lo arreglo buscando palabras enteras y sus plurales.",
		),
		Entry::Work(Work {
			seconds: 0,
			files: 1,
			steps: vec![Step::Writing {
				path: "pruebas/buscar.test.ts".into(),
				added: 36,
				lines,
			}],
		}),
	])
}

fn bizum() -> Conversation {
	let step = |text: &str, detail: &str| ProposedStep {
		text: text.into(),
		detail: detail.into(),
	};
	conversation(vec![
		person("Que se pueda pagar con Bizum además de con tarjeta"),
		agent("Toca pagos, así que no empiezo hasta que lo apruebes."),
		Entry::Proposal(Proposal {
			files: 8,
			reason: Some("Toca pagos".into()),
			steps: vec![
				step(
					"Bizum junto a la tarjeta",
					"Misma página de pago, con tu banco de ahora",
				),
				step(
					"Apuntar el pago solo cuando el banco lo confirme",
					"Si tarda, el pedido queda en espera",
				),
				step("Devolver desde el pedido", "Igual que una tarjeta"),
			],
			untouched: Some("pagos con tarjeta ni pedidos ya hechos".into()),
			approved: None,
		}),
	])
}

fn events() -> Conversation {
	let options = ["Solo ese día", "Todas", "Preguntarlo cada vez"];
	let details = [
		"Las demás semanas se quedan. Es lo que hacen casi todos los calendarios.",
		"Desaparece la cita entera",
		"Un paso más al borrar",
	];
	conversation(vec![Entry::Question(Question {
		id: QuestionId(2),
		text: "Si alguien borra una cita que se repite cada semana, ¿qué borro?".into(),
		options: options.map(String::from).to_vec(),
		details: details.map(String::from).to_vec(),
		about: None,
		answer: None,
	})])
}
