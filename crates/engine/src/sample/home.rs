//! The list of projects in the screens where a task starts and a project is added.

use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use super::{
	AYUDANTE,
	bots::{bot, person, text},
	data, world,
};
use crate::{
	Agent, Available, Bot, BotShape, BotState, Data, Face, Look, NewAgent, Origin, Project,
	ProjectId, QuestionId, When, World,
	agent::Model,
	bots::{Choices, Piece, Power, Said, Talk},
	forge::Slug,
	others::{AddStep, Adding, Fork, Stage, Took},
};

const WHICH: &str = "¿Qué proyecto añadimos? Cuéntame qué quieres hacer, o pégame el enlace.";

const TOLD: &str = "Mira solo las fechas y las horas que ha tocado la tarea.

Busca:
- Fechas que se guardan sin su zona horaria, o que se comparan con otra que tiene una distinta.
- Días que se cuentan con horas: el cambio de hora hace que uno tenga 23 o 25.
- Fechas que se enseñan en un idioma que no es el de quien las lee.

De cada fallo di el archivo y la línea, qué fecha lo provoca y qué se vería. Si no hay ninguno, dilo en una frase.";

/// The project that is being added in some of them.
pub const ADDED: ProjectId = ProjectId(9);

pub fn available() -> Arc<[Available]> {
	let model = |id: &str, name: &str| Model {
		id: id.into(),
		name: name.into(),
		description: String::new(),
	};
	[
		Available {
			agent: Agent::Claude,
			models: [
				model("opus", "Opus 5.6"),
				model("sonnet", "Sonnet 5.6"),
				model("haiku", "Haiku 5.5"),
			]
			.into(),
		},
		Available {
			agent: Agent::Codex,
			models: [model("gpt-5.5-codex", "GPT-5.5 Codex")].into(),
		},
	]
	.into()
}

/// Nothing yet, but the bot that comes with the app.
pub fn first_day(now: SystemTime) -> World {
	World {
		projects: Vec::new(),
		bots: vec![helper(&world(now), "¿Por dónde empezamos?", now)],
		..World::default()
	}
}

/// The first day, with the one who answers at hand.
pub fn begins(now: SystemTime) -> Data {
	talks(first_day(now), Vec::new(), now)
}

/// One project, without tasks.
pub fn empty_project(now: SystemTime) -> World {
	World {
		projects: vec![project("riego", Look::ALL[5], Origin::Own)],
		bots: vec![helper(&world(now), "riego ya está listo", now)],
		..World::default()
	}
}

fn others_added(now: SystemTime) -> World {
	let mut world = world(now);
	world.bots[0] = helper(&world, "¿Qué falla?", now);
	let others = world
		.projects
		.iter()
		.position(|project| project.origin == Origin::Others)
		.unwrap_or(0);
	world
		.projects
		.insert(others, project("trazos", Look::ALL[4], Origin::Others));
	world
}

/// A project of others, just added by talking.
pub fn adds_others(now: SystemTime) -> Data {
	let trazos = Slug {
		owner: "trazos".into(),
		name: "trazos".into(),
	};
	let fork = Fork::In("ana".into());
	let took = |step, seconds, command: Option<&str>| Took {
		step,
		time: Duration::from_secs(seconds),
		command: command.map(Into::into),
	};
	let asked = Piece::Question(Choices {
		id: QuestionId(1),
		options: vec!["Sí".into(), "No".into()],
		power: Some(Power::BringProject {
			project: trazos.clone(),
			fork: fork.clone(),
		}),
		job: None,
		bot: None,
		agent: None,
		answer: Some("Sí".into()),
	});
	let added = Piece::Adding(Adding {
		stage: Stage::Added(ADDED),
		took: vec![
			took(AddStep::Copy, 4, Some("gh repo fork trazos/trazos")),
			took(AddStep::Bring, 12, None),
			took(AddStep::Read, 5, None),
		],
		..Adding::new(trazos, fork)
	});
	let said = vec![
		bot(now, vec![Piece::NewProject, text(WHICH)]),
		person(
			now,
			"Quiero arreglar un fallo de trazos, la librería de dibujo, y mandárselo",
		),
		bot(
			now,
			vec![
				text(
					"La he encontrado: [trazos/trazos](https://github.com/trazos/trazos). Es de \
					 otros, así que trabajaré dentro de una caja: su código no ve tus carpetas ni \
					 tus claves.",
				),
				text(
					"Para mandarles el arreglo necesito una copia en tu cuenta de GitHub. ¿La hago?",
				),
				asked,
			],
		),
		person(now, "Sí"),
		bot(now, vec![added, text("¿Qué falla? Te abro la tarea.")]),
	];
	talks(others_added(now), said, now)
}

/// A project of the person, just added by talking.
pub fn adds_own(now: SystemTime) -> Data {
	let said = vec![
		bot(now, vec![text(WHICH)]),
		person(now, "Una web para apuntar cuándo riego las plantas"),
		bot(now, vec![text("¿Es para ti, o es un encargo?")]),
		person(now, "Para mí"),
		bot(
			now,
			vec![
				text("Hecho. Se queda en el PC hasta que me pidas subirlo."),
				Piece::Project {
					project: ADDED,
					empty: true,
				},
				text("¿Hago una primera versión, para que la veas?"),
			],
		),
	];
	talks(empty_project(now), said, now)
}

/// An agent for one job that the person asked for, before they say yes.
pub fn makes_agent(now: SystemTime) -> Data {
	let proposed = Piece::Question(Choices {
		id: QuestionId(1),
		options: vec!["Sí".into(), "No".into()],
		power: None,
		job: None,
		bot: None,
		agent: Some(NewAgent {
			changes: None,
			name: "Cronista".into(),
			line: "Mira que las fechas se guarden y se digan bien".into(),
			face: Face {
				shape: BotShape::Egg,
				color: 0x45b07f,
			},
			instructions: TOLD.into(),
			writes: false,
			when: When::AfterEach,
		}),
		answer: None,
	});
	let said = vec![
		bot(
			now,
			vec![
				Piece::NewAgent { changes: None },
				text("¿Qué tiene que mirar, y de qué quieres que te avise?"),
			],
		),
		person(
			now,
			"Las fechas. Ya van tres veces que una reserva sale un día antes",
		),
		bot(
			now,
			vec![
				text("Solo mira y te avisa, no cambia nada. ¿Lo añado?"),
				proposed,
			],
		),
	];
	talks(world(now), said, now)
}

fn talks(world: World, said: Vec<Said>, now: SystemTime) -> Data {
	let mut all = Data { world, ..data(now) };
	let said = said.into_iter().map(Arc::new).collect();
	all.bots.talks.insert(AYUDANTE, Arc::new(Talk { said }));
	if let Some(inside) = all.bots.insides.get_mut(&AYUDANTE) {
		let inside = Arc::make_mut(inside);
		inside.agent = Some(Agent::Claude);
		inside.model = Some("Opus 5.6".into());
	}
	all
}

fn helper(world: &World, last: &str, now: SystemTime) -> Arc<Bot> {
	Arc::new(Bot {
		last: last.into(),
		state: BotState::Calm,
		changed_at: now,
		..(*world.bots[0]).clone()
	})
}

fn project(name: &str, look: Look, origin: Origin) -> Arc<Project> {
	Arc::new(Project {
		id: ADDED,
		name: name.into(),
		path: format!("/home/ana/{name}").into(),
		look,
		origin,
		missing: false,
		git: true,
		tasks: Vec::new(),
	})
}
