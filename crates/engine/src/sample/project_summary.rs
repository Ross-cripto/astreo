//! The summary of `recetario` for the 30 days the drawing shows.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use crate::{
	Agent, Bot, BotId, BotShape, BotState, Data, Look, Origin, Project, ProjectId, TaskId, World,
	project::{AgentTokens, Day, DayTotals, Period, Summary, TaskTokens, day_of, summarize},
};

/// Of each day of December: thousands of tokens of Claude and of Codex in hundreds, and lines
/// added and removed.
#[rustfmt::skip]
const DAYS: [(u32, u64, u64, u64, u64); 30] = [
	(2, 14, 0, 33, 6), (3, 18, 5, 40, 10), (4, 12, 3, 42, 8), (5, 6, 0, 8, 3), (6, 0, 0, 0, 0),
	(7, 10, 0, 26, 6), (8, 4, 0, 4, 2), (9, 17, 4, 50, 6), (10, 21, 6, 53, 14), (11, 19, 0, 49, 8),
	(12, 9, 0, 14, 4), (13, 2, 0, 4, 1), (14, 16, 0, 45, 6), (15, 23, 5, 55, 15),
	(16, 26, 0, 62, 9), (17, 18, 8, 39, 13), (18, 22, 3, 65, 10), (19, 11, 0, 19, 6),
	(20, 3, 0, 7, 1), (21, 15, 6, 50, 6), (22, 19, 4, 45, 12), (23, 14, 0, 36, 6),
	(24, 4, 0, 5, 2), (25, 0, 0, 0, 0), (26, 8, 0, 24, 4), (27, 5, 0, 5, 2), (28, 17, 5, 48, 6),
	(29, 24, 7, 73, 18), (30, 31, 9, 82, 14), (31, 25, 4, 63, 14),
];

pub fn summary() -> Summary {
	let december = |day| Day::from_ymd_opt(2026, 12, day).expect("a day of December");
	let agents = |claude: u64, codex: u64| {
		[(Agent::Claude, claude), (Agent::Codex, codex)]
			.into_iter()
			.filter(|(_, tokens)| *tokens > 0)
			.map(|(agent, tokens)| AgentTokens {
				agent,
				tokens: tokens * 100_000,
			})
			.collect()
	};
	use Agent::{Claude, Codex};
	let tasks = [
		(1, "Exportar recetas a PDF", Claude, 114),
		(2, "Buscar por ingrediente", Claude, 89),
		(101, "La lista de la compra suma cantidades", Claude, 72),
		(102, "Modo oscuro", Claude, 61),
		(3, "Fotos que no cargaban", Codex, 48),
		(103, "Unidades en los ingredientes", Claude, 39),
		(104, "Fotos más pequeñas en la lista", Codex, 21),
		(105, "Ordenar las recetas por tiempo", Claude, 9),
		(106, "Buscar recetas por nombre", Claude, 8),
		(107, "Librerías al día", Claude, 7),
		(108, "Guardar favoritas", Claude, 5),
		(109, "Compartir una receta", Claude, 4),
		(110, "Ordenar los ingredientes", Claude, 3),
		(111, "Corregir el pie de página", Claude, 2),
	];
	Summary {
		period: Period::Month,
		from: december(2),
		to: december(31),
		days: DAYS
			.iter()
			.map(|&(day, claude, codex, added, removed)| DayTotals {
				day: december(day),
				tokens: agents(claude, codex),
				added,
				removed,
			})
			.collect(),
		tokens: agents(413, 69),
		previous_tokens: Some(40_850_000),
		finished: 12,
		finished_without_changes: 9,
		worked: Duration::from_secs(21 * 3600),
		worked_per_task: Duration::from_secs(90 * 60),
		added: 1046,
		removed: 212,
		files: 38,
		by_task: tasks
			.into_iter()
			.map(|(id, title, agent, tokens)| TaskTokens {
				task: TaskId(id),
				title: title.into(),
				agent,
				discarded: id == 102,
				tokens: tokens * 100_000,
			})
			.collect(),
		started: true,
		no_lines: None,
	}
}

/// The same days as a shorter or a longer period shows them. Nothing of it is drawn.
pub fn summary_of(period: Period) -> Summary {
	let month = summary();
	let days: Vec<DayTotals> = match period {
		Period::Month => return month,
		Period::Week => month.days[month.days.len() - 7..].to_vec(),
		Period::All => {
			let before = month.days[5..17].iter().map(|day| DayTotals {
				day: day.day - chrono::Days::new(17),
				..day.clone()
			});
			before.chain(month.days.iter().cloned()).collect()
		}
	};
	let spent = |agent| {
		let used = days.iter().flat_map(|day| &day.tokens);
		used.filter(|used| used.agent == agent)
			.map(|used| used.tokens)
			.sum()
	};
	let tokens: Vec<AgentTokens> = [Agent::Claude, Agent::Codex]
		.map(|agent| AgentTokens {
			agent,
			tokens: spent(agent),
		})
		.to_vec();
	let all: u64 = tokens.iter().map(|used| used.tokens).sum();
	let of = |part: u64| part * all / month.total_tokens();
	let shown = if period == Period::Week {
		5
	} else {
		month.by_task.len()
	};
	let shown = &month.by_task[..shown];
	let of_shown: u64 = shown.iter().map(|task| task.tokens).sum();
	let by_task = shown.iter().map(|task| TaskTokens {
		tokens: task.tokens * all / of_shown,
		..task.clone()
	});
	Summary {
		period,
		from: days[0].day,
		to: month.to,
		previous_tokens: (period == Period::Week).then_some(all * 9 / 10),
		finished: of(month.finished as u64) as usize,
		finished_without_changes: of(month.finished_without_changes as u64) as usize,
		worked: Duration::from_secs(of(month.worked.as_secs()) / 3600 * 3600),
		added: days.iter().map(|day| day.added).sum(),
		removed: days.iter().map(|day| day.removed).sum(),
		files: of(month.files as u64) as usize,
		by_task: by_task.collect(),
		tokens,
		days,
		..month
	}
}

/// A person who has just brought their first project, in which nothing has happened.
pub fn new_project(now: SystemTime) -> Data {
	let id = ProjectId(1);
	let project = Project {
		id,
		name: "riego".into(),
		path: "/home/ana/riego".into(),
		look: Look::ALL[5],
		origin: Origin::Own,
		missing: false,
		git: true,
		tasks: Vec::new(),
	};
	let helper = Bot {
		id: BotId(1),
		name: "Ayudante".into(),
		purpose: "Lo que le pidas, en cualquier proyecto".into(),
		shape: BotShape::Ball,
		color: 0x8b78ff,
		state: BotState::Calm,
		last: "riego ya está listo".into(),
		changed_at: now,
		pinned: true,
	};
	// Without it, the app makes the helper that every person has.
	let inside = crate::bots::Inside {
		helper: true,
		..Default::default()
	};
	let nothing = summarize(&[], &[], Period::Month, day_of(now));
	Data {
		world: World {
			projects: vec![Arc::new(project)],
			bots: vec![Arc::new(helper)],
			..World::default()
		},
		summaries: HashMap::from([((id, Period::Month), Arc::new(nothing))]),
		bots: crate::bots::Kept {
			insides: HashMap::from([(BotId(1), Arc::new(inside))]),
			..Default::default()
		},
		..Data::default()
	}
}
