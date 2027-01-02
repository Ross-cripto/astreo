//! The bots that the tour shows.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use chrono::{DateTime, Local, NaiveTime};

use super::{MINUTE, PDF};
use crate::{
	BotId, CodeLine, CodeText, JobId, ProjectId, QuestionId, Span, TaskId, Token,
	bots::{
		Ability, Asked, Brings, Browser, Choices, Did, Finding, Friend, Hour, Inside, Job, Kept,
		Leave, Measure, Piece, Point, Power, Ran, Run, Said, Schedule, Steps, Talk, Tells, View,
		What,
	},
	browser::{Hands, Page, Sight},
};

pub(crate) const HELPER: BotId = BotId(1);
pub(crate) const WATCH: BotId = BotId(3);
pub(crate) const SCOUT: BotId = BotId(4);
pub(crate) const SHOP: ProjectId = ProjectId(2);

/// Over the ids of the tasks and the questions here.
pub(crate) const LAST: i64 = 1000;

/// The helper and the bot that the tour stops at, as they are from the start.
pub(super) fn kept(now: SystemTime) -> Kept {
	let clock = Times(now);
	let said = trouble(&clock).into_iter().map(Arc::new).collect();
	Kept {
		insides: HashMap::from([
			(HELPER, settled(helper(&clock))),
			(WATCH, settled(watch(&clock))),
		]),
		talks: HashMap::from([(WATCH, Arc::new(Talk { said }))]),
		..Kept::default()
	}
}

/// With what every bot of the design has.
pub(crate) fn settled(mut inside: Inside) -> Arc<Inside> {
	inside.model = Some("Opus 5.6".into());
	inside.last = LAST;
	Arc::new(inside)
}

/// The times of the design, which are all around a day.
pub(crate) struct Times(pub(crate) SystemTime);

impl Times {
	pub(crate) fn at(&self, days: i64, hour: u32, minute: u32) -> SystemTime {
		let day = DateTime::<Local>::from(self.0).date_naive() + chrono::Duration::days(days);
		let time = NaiveTime::from_hms_opt(hour, minute, 0).expect("the sample is valid");
		day.and_time(time)
			.and_local_timezone(Local)
			.earliest()
			.map_or(self.0, SystemTime::from)
	}

	pub(crate) fn today(&self, hour: u32, minute: u32) -> SystemTime {
		self.at(0, hour, minute)
	}

	pub(crate) fn minutes_ago(&self, minutes: u64) -> SystemTime {
		self.0 - Duration::from_secs(minutes * MINUTE)
	}
}

pub(crate) fn person(at: SystemTime, text: &str) -> Said {
	Said {
		at,
		what: What::Person {
			text: text.into(),
			chosen: false,
		},
	}
}

pub(crate) fn bot(at: SystemTime, pieces: Vec<Piece>) -> Said {
	Said {
		at,
		what: What::Bot {
			pieces: pieces.into_iter().map(Arc::new).collect(),
		},
	}
}

pub(crate) fn text(text: &str) -> Piece {
	Piece::Text(text.into())
}

pub(crate) fn did(text: &str, seconds: f32) -> Did {
	Did {
		text: text.into(),
		seconds,
		command: None,
		good: true,
	}
}

pub(crate) fn with_command(did: Did, command: &str) -> Did {
	Did {
		command: Some(command.into()),
		..did
	}
}

pub(crate) fn question(id: i64, yes: &str, no: &str) -> Piece {
	Piece::Question(Choices {
		id: QuestionId(id),
		options: vec![yes.into(), no.into()],
		power: None,
		job: None,
		bot: None,
		agent: None,
		answer: None,
	})
}

pub(crate) fn seconds(amount: f64) -> Measure {
	Measure {
		amount,
		unit: "s".into(),
	}
}

/// A line of the old cart, from its pieces and what each is.
fn code(number: u32, pieces: &[(&str, Option<Token>)]) -> CodeLine {
	let (mut line, mut spans) = (String::new(), Vec::new());
	for (piece, token) in pieces {
		let start = line.len() as u32;
		line.push_str(piece);
		if let Some(token) = token {
			spans.push(Span {
				start,
				end: line.len() as u32,
				token: *token,
			});
		}
	}
	CodeLine {
		path: "src/carrito/viejo.ts".into(),
		number,
		code: CodeText {
			text: line.into(),
			spans,
		},
	}
}

fn trouble(clock: &Times) -> Vec<Said> {
	const MARK: Option<Token> = Some(Token::Punctuation);
	const WORD: Option<Token> = Some(Token::Keyword);
	let lines = vec![
		code(
			47,
			&[
				("  ", None),
				("const", WORD),
				(" lineas ", None),
				("=", MARK),
				(" carrito", None),
				(".", MARK),
				("lineas", None),
				(";", MARK),
			],
		),
		code(
			48,
			&[
				("  ", None),
				("return", WORD),
				(" lineas", None),
				(".", MARK),
				("at", Some(Token::Function)),
				("(", MARK),
				("-", None),
				("1", Some(Token::Number)),
				(").", MARK),
				("total", None),
				(";", MARK),
			],
		),
		code(49, &[("}", MARK)]),
	];
	vec![
		person(clock.minutes_ago(8), "¿Algo raro esta noche?"),
		bot(
			clock.minutes_ago(8),
			vec![
				text("Un error nuevo. Sale del carrito viejo, el que ya se está quitando."),
				Piece::Finding(Finding {
					title: "Al abrir un carrito vacío falta el total".into(),
					detail: "4 veces desde las 23:10, a 3 personas".into(),
					new: true,
					lines,
					fails: Some(48),
				}),
			],
		),
		person(clock.minutes_ago(2), "¿Y el correo de aviso, sigue lento?"),
		bot(
			clock.minutes_ago(0),
			vec![
				text(
					"Sigue lento, unos 12 segundos. He preguntado a Ojeador si nos pasa solo a \
				nosotros.",
				),
				Piece::Steps(Steps {
					did: vec![
						did("Mandó 42 correos de prueba", 12.),
						with_command(did("Sacó la media", 2.), "npm run correo:medir"),
					],
				}),
				Piece::Asked(Asked {
					bot: SCOUT,
					said: vec![
					(
						WATCH,
						"¿Conoces envíos lentos con la librería del correo, la 4.2.0?".into(),
					),
					(
						SCOUT,
						"Sí, es un fallo suyo: abre una conexión por cada correo. Lo arreglaron \
						ayer en la 4.2.1."
							.into(),
					),
				],
				}),
				text(
					"Es de la librería y ya está arreglado en la 4.2.1. ¿Abro una tarea para subirla?",
				),
				question(1, "Abrir la tarea", "Ahora no"),
			],
		),
	]
}

/// The seconds of each night, the last one today's.
pub(crate) fn payments(clock: &Times) -> Vec<Point> {
	let nights = [
		2.1, 2.0, 2.3, 1.9, 2.2, 2.6, 2.2, 2.0, 2.1, 2.4, 2.2, 1.9, 2.1, 1.8,
	];
	(-13..)
		.zip(nights)
		.map(|(day, amount)| Point {
			at: clock.at(day, 3, 0),
			value: seconds(amount),
		})
		.collect()
}

pub(crate) fn can(text: &str, since: SystemTime) -> Ability {
	let leave = Leave::Given {
		since,
		per_day: None,
	};
	Ability::new(text, None, leave)
}

pub(crate) fn never(text: &str) -> Ability {
	Ability::new(text, None, Leave::Never)
}

pub(crate) fn job(clock: &Times, id: i64, name: &str, when: Schedule, view: View) -> Arc<Job> {
	let now = DateTime::<Local>::from(clock.0);
	Arc::new(Job {
		id: JobId(id),
		name: name.into(),
		what: String::new(),
		when,
		view,
		tells: Tells::Always,
		on: true,
		next: when.next(&now).map(SystemTime::from),
		runs: Vec::new(),
	})
}

pub(crate) const fn daily(hour: u8) -> Schedule {
	Schedule::Daily {
		at: Hour::new(hour, 0),
	}
}

pub(crate) fn helper(clock: &Times) -> Inside {
	Inside {
		made_at: clock.at(-40, 10, 0),
		purpose: "Lo que le pidas, en cualquier proyecto".into(),
		helper: true,
		// Its two jobs are below.
		mornings: Some(Vec::new()),
		jobs: vec![
			job(
				clock,
				101,
				"Contarte lo que te espera",
				daily(9),
				View::Card,
			),
			job(
				clock,
				102,
				"Contarte lo que ha quedado",
				daily(20),
				View::Card,
			),
		],
		brings: Some(Brings {
			title: "Hoy te esperan 3 cosas".into(),
			detail: String::new(),
			question: None,
			see: None,
			tasks: vec![PDF, TaskId(4), TaskId(6)],
			at: clock.today(9, 0),
		}),
		..Inside::default()
	}
}

fn watch(clock: &Times) -> Inside {
	let december = |day: i64| clock.at(day - 31, 10, 0);
	let run = |at, amount| Run {
		at,
		good: true,
		value: Some(seconds(amount)),
	};
	let nights = Arc::new(Job {
		what: "Paga un pedido de prueba y mide los segundos.".into(),
		tells: Tells::Over(seconds(3.)),
		runs: payments(clock)
			.into_iter()
			.rev()
			.map(|point| run(point.at, point.value.amount))
			.collect(),
		..(*job(
			clock,
			301,
			"Lo que tarda el pago",
			Schedule::Daily {
				at: Hour::new(3, 0),
			},
			View::Chart,
		))
		.clone()
	});
	Inside {
		made_at: december(18),
		purpose: "Que la tienda no falle sin que te enteres".into(),
		abilities: vec![
			can("Leer los registros de la tienda", december(18)),
			can("Hacer pedidos de prueba", december(18)),
			can("Medir el correo de aviso", december(28)),
			Ability::new(
				"Abrir tareas en tienda",
				Some(Power::OpenTasks { project: SHOP }),
				Leave::Ask,
			),
			never("Cambiar el código"),
			never("Escribir a tus clientes"),
		],
		jobs: vec![
			nights,
			job(clock, 302, "Errores de la noche", daily(8), View::Card),
			job(
				clock,
				303,
				"Avisar si falla el pago",
				Schedule::Every { minutes: 10 },
				View::Card,
			),
			job(
				clock,
				304,
				"Copiar la base de datos",
				daily(4),
				View::Sentence,
			),
			job(
				clock,
				305,
				"Medir el correo de aviso",
				Schedule::OnDemand,
				View::Sentence,
			),
		],
		friends: vec![Friend {
			bot: SCOUT,
			about: "El fallo de la librería del correo".into(),
			at: clock.today(9, 21),
		}],
		commands: vec![
			Ran {
				line: "npm run base:copiar".into(),
				good: true,
				at: clock.today(4, 0),
			},
			Ran {
				line: "npm run correo:medir".into(),
				good: true,
				at: clock.today(9, 20),
			},
		],
		browser: Some(Browser::new(shop())),
		..Inside::default()
	}
}

/// The page where a bot tries what was just changed.
fn shop() -> Arc<Page> {
	let sight = Sight {
		address: "https://tienda.example/carrito".into(),
		..Sight::default()
	};
	Page::still(include_bytes!("tienda.png"), 2., Hands::Bot, sight)
}
