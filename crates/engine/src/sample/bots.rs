//! The bots of the design: what each has said, may do and does.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use chrono::{DateTime, Local, NaiveTime};

use super::{MINUTE, PDF, data};
use crate::{
	Agent, Bot, BotId, BotShape, BotState, CodeLine, CodeText, Data, JobId, ProjectId, QuestionId,
	Span, TaskId, Token, World,
	bots::{
		Ability, Asked, Brings, Browser, Chart, Choices, Control, Day, Did, Figure, Finding,
		Friend, Heard, Hour, Inside, Job, Keeps, Kept, Leave, Measure, Memory, NewJob, Owner,
		Picture, Piece, Point, Power, Ran, Request, Row, Run, Said, Schedule, Source, Steps, Talk,
		Tells, View, What,
	},
};

const HELPER: BotId = BotId(1);
const COMPASS: BotId = BotId(2);
const WATCH: BotId = BotId(3);
const SCOUT: BotId = BotId(4);
const TELLER: BotId = BotId(5);

const SHOP: ProjectId = ProjectId(2);
/// Over the ids of the tasks and the questions here.
const LAST: i64 = 1000;
const OLD_CART: TaskId = TaskId(5);

/// The drawings of the bots, by what is in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotScene {
	/// The first page, with what each bot has for the person.
	Today,
	/// Only the bot that is there from the start.
	First,
	/// A bot tells what went wrong in the night.
	Trouble,
	/// Its browser beside the conversation, with the control in the person's hands.
	Beside,
	/// A bot asks for one more ability.
	Grows,
	/// One that does nothing in the projects.
	Free,
	/// The same one before it was given anything to do.
	Jobless,
	/// Its browser inside the conversation.
	Browser,
	/// Its tasks.
	Jobs,
	/// Making a bot by talking.
	Making,
}

/// What there is in one of the drawings, and the bot it is about.
pub fn bot_scene(scene: BotScene, now: SystemTime) -> (Data, BotId) {
	let mut all = data(now);
	let clock = Times(now);
	let bot = match scene {
		BotScene::Today => {
			for (bot, inside) in today(&clock) {
				let known = all.bots.insides.entry(bot).or_default();
				let known = Arc::make_mut(known);
				(known.jobs, known.brings) = (inside.jobs, inside.brings);
			}
			let tasks = all
				.world
				.projects
				.iter_mut()
				.flat_map(|project| Arc::make_mut(project).tasks.iter_mut());
			for task in tasks.filter(|task| task.id == PDF) {
				Arc::make_mut(task).state = crate::TaskState::Waiting(crate::Need::Answer);
			}
			HELPER
		}
		BotScene::First => {
			all.world.bots.retain(|bot| bot.id == HELPER);
			all.bots.insides.retain(|bot, _| *bot == HELPER);
			all.bots.talks.clear();
			all.world.projects.clear();
			let helper = Arc::make_mut(all.bots.insides.get_mut(&HELPER).expect("it is there"));
			(helper.brings, helper.jobs) = (None, Vec::new());
			HELPER
		}
		BotScene::Trouble => WATCH,
		BotScene::Grows => {
			talk(&mut all, WATCH, grows(&clock));
			WATCH
		}
		BotScene::Jobs => {
			talk(&mut all, WATCH, jobs_talk(&clock));
			WATCH
		}
		BotScene::Free => COMPASS,
		BotScene::Jobless => {
			let compass = all.bots.insides.get_mut(&COMPASS).expect("it is there");
			Arc::make_mut(compass).jobs.clear();
			COMPASS
		}
		BotScene::Browser => {
			talk(&mut all, COMPASS, browser_talk(&clock));
			browse(&mut all, flights());
			COMPASS
		}
		BotScene::Beside => {
			talk(&mut all, COMPASS, beside(&clock));
			browse(&mut all, payment());
			COMPASS
		}
		BotScene::Making => {
			all.bots.insides.insert(TELLER, Arc::new(teller(&clock)));
			talk(&mut all, TELLER, making(&clock));
			TELLER
		}
	};
	rows(&mut all.world, scene, &clock);
	(all, bot)
}

fn talk(all: &mut Data, bot: BotId, said: Vec<Said>) {
	let said = said.into_iter().map(Arc::new).collect();
	all.bots.talks.insert(bot, Arc::new(Talk { said }));
}

fn browse(all: &mut Data, browser: Browser) {
	if let Some(inside) = all.bots.insides.get_mut(&COMPASS) {
		Arc::make_mut(inside).browser = Some(browser);
	}
}

/// The rows of the sidebar, which are not the same in each drawing.
fn rows(world: &mut World, scene: BotScene, clock: &Times) {
	use BotState::{Calm, News, Waiting};
	let now = clock.0;
	let mut row = |bot: BotId, state: BotState, at: SystemTime, last: &str| {
		if let Some(known) = world.bots.iter_mut().find(|known| known.id == bot) {
			let known = Arc::make_mut(known);
			(known.state, known.changed_at, known.last) = (state, at, last.into());
		}
	};
	row(HELPER, News, clock.today(9, 0), "Hoy te esperan 3 cosas");
	row(
		COMPASS,
		if matches!(scene, BotScene::Free | BotScene::Jobless) {
			Calm
		} else {
			News
		},
		clock.today(8, 2),
		"Lisboa ha bajado a 62 €",
	);
	match scene {
		BotScene::First => row(HELPER, Calm, now, "¿Por dónde empezamos?"),
		BotScene::Trouble => row(WATCH, Waiting, now, "¿Abro la tarea?"),
		BotScene::Grows => row(WATCH, Waiting, now, "¿Abro yo las tareas?"),
		BotScene::Browser => row(COMPASS, Waiting, now, "¿A qué hora sales?"),
		BotScene::Beside => row(COMPASS, Waiting, now, "Te toca pagar"),
		_ => {}
	}
	let (purpose, color, last) = match scene {
		BotScene::Today => (
			"Lo que cambia en tus proyectos",
			0xbb5fd6,
			"¿Te hago ya el primero?",
		),
		BotScene::Making => ("", 0xbb5fd6, "¿Te gusta así?"),
		_ => return,
	};
	let teller = Arc::new(Bot {
		id: TELLER,
		name: "Cronista".into(),
		purpose: purpose.into(),
		shape: BotShape::Cloud,
		color,
		state: Waiting,
		last: last.into(),
		changed_at: now,
		pinned: false,
	});
	let place = world.bots.iter().position(|bot| bot.id == COMPASS);
	world.bots.insert(place.unwrap_or(0), teller);
}

/// What the bots of the app with the data of the design have from the start.
pub(super) fn kept(now: SystemTime) -> Kept {
	let clock = Times(now);
	let said = [
		(HELPER, helper_talk(&clock)),
		(COMPASS, free(&clock)),
		(WATCH, trouble(&clock)),
		(SCOUT, scout_talk(&clock)),
	];
	let mut insides = HashMap::from([
		(HELPER, helper(&clock)),
		(COMPASS, compass(&clock)),
		(WATCH, watch(&clock)),
		(SCOUT, scout(&clock)),
	]);
	for inside in insides.values_mut() {
		inside.model = Some("Opus 5.6".into());
		inside.last = LAST;
	}
	Kept {
		insides: insides
			.into_iter()
			.map(|(bot, inside)| (bot, Arc::new(inside)))
			.collect(),
		talks: said
			.into_iter()
			.map(|(bot, said)| {
				let said = said.into_iter().map(Arc::new).collect();
				(bot, Arc::new(Talk { said }))
			})
			.collect(),
		memory: Arc::new(memory(&clock)),
		..Kept::default()
	}
}

/// What a bot answers in the app with the data of the design, one after another.
pub fn lines() -> Vec<Vec<Heard>> {
	let text = |text: &str| -> Vec<Heard> {
		text.split_inclusive(' ')
			.map(|word| Heard::Text(word.into()))
			.collect()
	};
	let did = |text: &str, seconds, command: Option<&str>| Heard::Did {
		text: text.into(),
		seconds,
		command: command.map(Into::into),
		good: true,
	};
	let mut looks = vec![Heard::Doing("Mirando los registros".into())];
	looks.extend(text("Lo he mirado y está todo como siempre. "));
	looks.push(did(
		"Leyó los registros de hoy",
		3.,
		Some("tail -n 200 registros.log"),
	));
	looks.extend(text("¿Lo miro también mañana?"));
	looks.push(Heard::Question {
		options: vec!["Sí, míralo".into(), "No hace falta".into()],
		power: None,
		job: Some(NewJob {
			name: "Mirar los registros".into(),
			what: "Lee los registros y dime si hay algo raro.".into(),
			when: Schedule::Daily {
				at: Hour::new(9, 0),
			},
			view: View::Sentence,
			tells: Tells::Failing,
			runs: Vec::new(),
		}),
		bot: None,
	});
	let mut keeps = text("Hecho. ");
	keeps.push(Heard::Remember {
		text: "Te gusta que mire los registros por la mañana.".into(),
		of_person: false,
		line: None,
	});
	let mut asks = text("Ya van tres veces que me lo pides. ¿Lo hago yo cuando haga falta?");
	asks.push(Heard::Wants {
		title: "Abrir tareas sin preguntarte".into(),
		only: "Solo por errores de la tienda".into(),
		power: Power::OpenTasks { project: SHOP },
		also: Vec::new(),
		per_day: Some(3),
		options: None,
	});
	vec![looks, keeps, asks, text("De acuerdo.")]
}

/// The times of the design, which are all around a day.
struct Times(SystemTime);

impl Times {
	fn at(&self, days: i64, hour: u32, minute: u32) -> SystemTime {
		let day = DateTime::<Local>::from(self.0).date_naive() + chrono::Duration::days(days);
		let time = NaiveTime::from_hms_opt(hour, minute, 0).expect("the sample is valid");
		day.and_time(time)
			.and_local_timezone(Local)
			.earliest()
			.map_or(self.0, SystemTime::from)
	}

	fn today(&self, hour: u32, minute: u32) -> SystemTime {
		self.at(0, hour, minute)
	}

	fn minutes_ago(&self, minutes: u64) -> SystemTime {
		self.0 - Duration::from_secs(minutes * MINUTE)
	}
}

pub(super) fn person(at: SystemTime, text: &str) -> Said {
	Said {
		at,
		what: What::Person { text: text.into() },
	}
}

pub(super) fn bot(at: SystemTime, pieces: Vec<Piece>) -> Said {
	Said {
		at,
		what: What::Bot {
			pieces: pieces.into_iter().map(Arc::new).collect(),
		},
	}
}

pub(super) fn text(text: &str) -> Piece {
	Piece::Text(text.into())
}

fn did(text: &str, seconds: f32) -> Did {
	Did {
		text: text.into(),
		seconds,
		command: None,
		good: true,
	}
}

fn with_command(did: Did, command: &str) -> Did {
	Did {
		command: Some(command.into()),
		..did
	}
}

fn question(id: i64, yes: &str, no: &str) -> Piece {
	Piece::Question(Choices {
		id: QuestionId(id),
		options: vec![yes.into(), no.into()],
		power: None,
		job: None,
		bot: None,
		answer: None,
	})
}

fn answered(id: i64, answer: &str) -> Piece {
	Piece::Question(Choices {
		id: QuestionId(id),
		options: vec![answer.into()],
		power: None,
		job: None,
		bot: None,
		answer: Some(answer.into()),
	})
}

fn seconds(amount: f64) -> Measure {
	Measure {
		amount,
		unit: "s".into(),
	}
}

fn png(bytes: &'static [u8]) -> Picture {
	Picture::Bytes(bytes.into())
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

fn grows(clock: &Times) -> Vec<Said> {
	vec![
		bot(
			clock.at(-1, 8, 5),
			vec![
				text("Un error nuevo: al abrir un carrito vacío falta el total. ¿Abro una tarea?"),
				answered(1, "Sí, ábrela"),
			],
		),
		person(clock.at(-1, 8, 20), "Sí, ábrela"),
		bot(clock.at(-1, 8, 20), vec![Piece::Task(OLD_CART)]),
		bot(
			clock.today(9, 38),
			vec![
				text(
					"Te he preguntado 6 veces si abría una tarea, y las 6 dijiste que sí. ¿Las abro \
				yo?",
				),
				Piece::Wants(Request {
					id: QuestionId(2),
					title: "Abrir tareas sin preguntarte".into(),
					only: "Solo por errores de la tienda".into(),
					power: Power::OpenTasks { project: SHOP },
					also: Vec::new(),
					per_day: Some(3),
					options: Some(("Sí, ábrelas tú".into(), "Sigue preguntando".into())),
					given: None,
				}),
			],
		),
	]
}

fn jobs_talk(clock: &Times) -> Vec<Said> {
	let chart = Piece::Chart(Chart {
		title: "Lo que tarda el pago".into(),
		points: payments(clock),
		limit: Some(seconds(3.)),
	});
	vec![
		person(
			clock.at(-1, 19, 30),
			"Mide cada noche lo que tarda el pago y enséñamelo en una gráfica",
		),
		bot(
			clock.at(-1, 19, 31),
			vec![
				text("Hecho. He sacado también las noches de antes, de los registros."),
				Piece::NewJob("Lo que tarda el pago".into()),
			],
		),
		bot(
			clock.today(3, 0),
			vec![text("La más rápida en dos semanas."), chart],
		),
		bot(
			clock.today(4, 0),
			vec![
				text("La copia de la tienda está guardada. La he abierto y está entera."),
				Piece::Steps(Steps {
					did: vec![
						did("Copió los pedidos, los clientes y los productos", 58.),
						with_command(
							did("Abrió la copia para comprobarla", 14.),
							"npm run base:copiar",
						),
					],
				}),
			],
		),
	]
}

/// The seconds of each night, the last one today's.
fn payments(clock: &Times) -> Vec<Point> {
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

fn free(clock: &Times) -> Vec<Said> {
	let row = |title: &str, best: Option<&str>, detail: &str, value: &str| Row {
		title: title.into(),
		best: best.map(Into::into),
		detail: detail.into(),
		value: value.into(),
		link: Some("https://vuelasur.example/madrid-lisboa".into()),
	};
	vec![
		person(
			clock.at(-3, 21, 40),
			"Quiero ir a Lisboa un fin de semana de febrero. Avísame si baja de 70 €",
		),
		bot(
			clock.at(-3, 21, 40),
			vec![
				text("Miro cada mañana a las 8:00 y solo te escribo si baja."),
				Piece::NewJob("Vuelos a Lisboa".into()),
			],
		),
		bot(
			clock.today(8, 2),
			vec![
				text("Ha bajado a 62 €, ida y vuelta. Es lo más bajo desde que miro."),
				Piece::Rows(vec![
					row(
						"12 a 14 de febrero",
						Some("el más barato"),
						"Viernes 18:40, domingo 20:15, directo",
						"62 €",
					),
					row(
						"26 a 28 de febrero",
						None,
						"Viernes 19:05, domingo 21:30, directo",
						"68 €",
					),
					row(
						"5 a 7 de febrero",
						None,
						"Viernes 17:20, domingo 19:50, directo",
						"69 €",
					),
				]),
			],
		),
		person(clock.today(8, 20), "El 12. ¿Qué tiempo suele hacer?"),
		bot(
			clock.today(8, 20),
			vec![
				text("Unos 15 grados de día, y puede llover. Lleva algo para el agua."),
				Piece::Remembers("Prefieres salir el viernes por la tarde".into()),
			],
		),
	]
}

/// How both conversations with the browser start.
fn booking(clock: &Times) -> Vec<Said> {
	vec![
		bot(
			clock.today(8, 2),
			vec![text(
				"Ha bajado a 62 €, ida y vuelta, del 12 al 14 de febrero.",
			)],
		),
		person(clock.today(8, 31), "Resérvalo, pero pago yo"),
		bot(
			clock.today(8, 59),
			vec![
				Piece::Browser(Steps {
					did: vec![
						did("Abrió vuelasur.example", 3.),
						did("Buscó Madrid a Lisboa, del 12 al 14", 6.),
						did("Eligió la vuelta, domingo a las 20:15", 4.),
					],
				}),
				text(
					"El de las 18:40 ha subido a 74 € mientras lo reservaba. El de las 21:10 sigue a \
				62 €. ¿A qué hora sales?",
				),
			],
		),
	]
}

fn browser_talk(clock: &Times) -> Vec<Said> {
	booking(clock)
}

fn beside(clock: &Times) -> Vec<Said> {
	let mut said = booking(clock);
	said.push(person(clock.today(9, 27), "A las 21:10"));
	said.push(bot(
		clock.today(9, 39),
		vec![text(
			"Ya está en el pago. Te paso el control para la tarjeta.",
		)],
	));
	said
}

fn flights() -> Browser {
	Browser {
		host: "vuelasur.example".into(),
		path: "/madrid-lisboa".into(),
		picture: png(include_bytes!("bots/vuelos.png")),
		size: (1360, 784),
		title: "La web de la aerolínea, con los vuelos de ida".into(),
		pointer: Some((1197.5, 443.2)),
		control: Control::Bot,
	}
}

fn payment() -> Browser {
	Browser {
		host: "vuelasur.example".into(),
		path: "/pago".into(),
		picture: png(include_bytes!("bots/pago.png")),
		size: (1320, 1552),
		title: "La página de pago de la aerolínea".into(),
		pointer: None,
		control: Control::Person,
	}
}

fn making(clock: &Times) -> Vec<Said> {
	let weekly = NewJob {
		name: "Contar la semana".into(),
		what: "Cuenta lo que ha cambiado esta semana en mis proyectos, con capturas.".into(),
		when: Schedule::Weekly {
			day: Day::Friday,
			at: Hour::new(17, 0),
		},
		view: View::Card,
		tells: Tells::Always,
		runs: Vec::new(),
	};
	let figure = |picture, text: &str, project| Figure {
		picture,
		text: text.into(),
		project: Some(ProjectId(project)),
	};
	vec![
		bot(
			clock.minutes_ago(3),
			vec![text("Hola. ¿De qué me encargo?")],
		),
		person(
			clock.minutes_ago(2),
			"De contar cada semana lo que cambia en mis proyectos, con capturas. Es para enseñarlo",
		),
		bot(
			clock.minutes_ago(0),
			vec![
				text("Así quedaría el de esta semana:"),
				Piece::Pictures {
					title: "Del 28 al 31 de diciembre".into(),
					figures: vec![
						figure(
							png(include_bytes!("bots/receta.png")),
							"Cada receta se descarga en PDF",
							1,
						),
						figure(
							png(include_bytes!("bots/bizum.png")),
							"Ya se paga con Bizum",
							2,
						),
					],
				},
				Piece::Question(Choices {
					id: QuestionId(1),
					options: vec!["Me gusta".into(), "Más corto".into()],
					power: None,
					job: Some(weekly),
					bot: None,
					answer: None,
				}),
			],
		),
	]
}

fn helper_talk(clock: &Times) -> Vec<Said> {
	vec![bot(
		clock.today(9, 0),
		vec![text(
			"Hoy te esperan 3 cosas. La primera es mirar cómo ha quedado el PDF de las recetas.",
		)],
	)]
}

fn scout_talk(clock: &Times) -> Vec<Said> {
	vec![
		person(
			clock.at(-1, 18, 10),
			"Búscame algo que arreglar en proyectos de otros",
		),
		bot(
			clock.at(-1, 18, 12),
			vec![
				text("Miro cada día a las 14:00 y te traigo los que se puedan hacer en una tarde."),
				Piece::NewJob("Buscar tareas nuevas".into()),
			],
		),
	]
}

fn can(text: &str, since: SystemTime) -> Ability {
	Ability {
		text: text.into(),
		power: None,
		leave: Leave::Given {
			since,
			per_day: None,
		},
	}
}

fn never(text: &str) -> Ability {
	Ability {
		text: text.into(),
		power: None,
		leave: Leave::Never,
	}
}

fn job(clock: &Times, id: i64, name: &str, when: Schedule, view: View) -> Arc<Job> {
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

const fn daily(hour: u8) -> Schedule {
	Schedule::Daily {
		at: Hour::new(hour, 0),
	}
}

fn helper(clock: &Times) -> Inside {
	Inside {
		made_at: clock.at(-40, 10, 0),
		purpose: "Lo que le pidas, en cualquier proyecto".into(),
		helper: true,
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

fn compass(clock: &Times) -> Inside {
	let december = |day: i64| clock.at(day - 31, 10, 0);
	Inside {
		made_at: december(19),
		purpose: "Encontrarte viajes baratos para cuando puedas ir".into(),
		abilities: vec![
			can("Buscar vuelos y precios", december(19)),
			can("Rellenar los datos del viaje", december(19)),
			can("Mirar si tienes libre", december(22)),
			never("Pagar o entrar con tu cuenta"),
			never("Abrir tareas en tus proyectos"),
		],
		jobs: vec![job(
			clock,
			201,
			"Mirar los vuelos a Lisboa",
			daily(8),
			View::Card,
		)],
		friends: vec![Friend {
			bot: HELPER,
			about: "Si tienes libre el 12 de febrero".into(),
			at: clock.today(8, 3),
		}],
		brings: Some(Brings {
			title: "Lisboa ha bajado a 62 €".into(),
			detail: "Ida y vuelta, del 12 al 14 de febrero".into(),
			question: None,
			see: Some("Ver los vuelos".into()),
			tasks: Vec::new(),
			at: clock.today(8, 2),
		}),
		browser: Some(flights()),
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
			Ability {
				text: "Abrir tareas en tienda".into(),
				power: Some(Power::OpenTasks { project: SHOP }),
				leave: Leave::Ask,
			},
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
		browser: Some(Browser {
			host: "tienda.example".into(),
			path: "/carrito".into(),
			picture: png(include_bytes!("bots/tienda.png")),
			size: (1320, 1552),
			title: "El carrito de la tienda".into(),
			pointer: None,
			control: Control::Bot,
		}),
		..Inside::default()
	}
}

fn scout(clock: &Times) -> Inside {
	Inside {
		made_at: clock.at(-20, 12, 0),
		purpose: "Encontrar tareas que puedas hacer en proyectos de otros".into(),
		abilities: vec![
			can("Leer proyectos abiertos", clock.at(-20, 12, 0)),
			never("Escribir en nombre tuyo"),
		],
		jobs: vec![job(
			clock,
			401,
			"Buscar tareas nuevas",
			daily(14),
			View::Card,
		)],
		friends: vec![Friend {
			bot: WATCH,
			about: "El fallo de la librería del correo".into(),
			at: clock.today(9, 21),
		}],
		..Inside::default()
	}
}

fn teller(clock: &Times) -> Inside {
	Inside {
		made_at: clock.minutes_ago(3),
		making: true,
		model: Some("Opus 5.6".into()),
		agent: Some(Agent::Claude),
		last: LAST,
		..Inside::default()
	}
}

/// What the first page lists, which is a little of what each does.
fn today(clock: &Times) -> Vec<(BotId, Inside)> {
	let soon = Arc::new(Job {
		next: Some(clock.today(9, 47)),
		..(*job(
			clock,
			303,
			"Avisar si falla el pago",
			Schedule::Every { minutes: 10 },
			View::Card,
		))
		.clone()
	});
	let (helper, compass, scout) = (helper(clock), compass(clock), scout(clock));
	let brings = Brings {
		title: "¿Te hago ya el primer resumen?".into(),
		detail: "Los cambios de esta semana en la tienda".into(),
		question: Some((QuestionId(1), vec!["Hazlo".into(), "Ahora no".into()])),
		see: None,
		tasks: Vec::new(),
		at: clock.0,
	};
	vec![
		(HELPER, helper),
		(COMPASS, compass),
		(
			WATCH,
			Inside {
				jobs: vec![
					soon,
					job(
						clock,
						301,
						"Medir lo que tarda el pago",
						daily(3),
						View::Chart,
					),
					job(
						clock,
						304,
						"Copiar la base de datos",
						daily(4),
						View::Sentence,
					),
				],
				..Inside::default()
			},
		),
		(SCOUT, scout),
		(
			TELLER,
			Inside {
				brings: Some(brings),
				..Inside::default()
			},
		),
	]
}

fn memory(clock: &Times) -> Memory {
	const INGREDIENT: TaskId = TaskId(2);
	const PHOTOS: TaskId = TaskId(3);
	const BIZUM: TaskId = TaskId(4);
	const CART: TaskId = TaskId(5);
	const EVENTS: TaskId = TaskId(6);
	const CLOCKS: TaskId = TaskId(7);
	let person = Owner::Person;
	let of = |project| Owner::Project(ProjectId(project));
	let (recipes, shop, calendar, dates) = (of(1), of(2), of(3), of(5));
	let (bot, task) = (Source::Bot, Source::Task);
	let mut memory = Memory::default();
	// The last one written comes first.
	let lines = [
		(person, "Respuestas cortas y en español", bot(HELPER), 27),
		(person, "Un PR, una sola cosa", Source::Person, 22),
		(
			person,
			"Por la mañana contesta desde el móvil",
			bot(HELPER),
			16,
		),
		(
			person,
			"Prefiere ver dos o tres opciones antes de decidir",
			task(PDF),
			13,
		),
		(
			person,
			"Nada de librerías nuevas si se puede hacer sin ellas",
			task(PDF),
			9,
		),
		(person, "Los textos de la web, de tú", task(INGREDIENT), 4),
		(
			person,
			"Los viernes no se sube nada a la tienda",
			bot(WATCH),
			2,
		),
		(shop, "Los precios se guardan en céntimos", task(CART), 26),
		(
			shop,
			"Las pruebas de pago van con la tarjeta de prueba",
			task(BIZUM),
			20,
		),
		(
			shop,
			"Bizum solo admite hasta 500 € por pedido",
			task(BIZUM),
			15,
		),
		(
			shop,
			"La app del móvil todavía usa el carrito viejo",
			task(CART),
			3,
		),
		(
			recipes,
			"Los ingredientes se guardan en gramos",
			task(INGREDIENT),
			25,
		),
		(
			recipes,
			"Las fotos se reducen a 1600 px al subirlas",
			task(PHOTOS),
			18,
		),
		(recipes, "El PDF se hace en el servidor", task(PDF), 1),
		(
			recipes,
			"Las pruebas tardan 3 minutos: primero, solo las que toca",
			task(PDF),
			1,
		),
		(
			calendar,
			"Las citas se guardan en hora de Madrid",
			task(EVENTS),
			21,
		),
		(
			calendar,
			"Dos citas iguales son la misma si coinciden hora y nombre",
			task(EVENTS),
			0,
		),
		(
			dates,
			"Cada cambio lleva su prueba o no lo aceptan",
			task(CLOCKS),
			11,
		),
		(
			dates,
			"Los mensajes de los commits, en inglés",
			task(CLOCKS),
			11,
		),
		(
			Owner::Bot(HELPER),
			"El PC tiene Ubuntu y 32 GB de memoria",
			bot(HELPER),
			29,
		),
		(
			Owner::Bot(HELPER),
			"Docker funciona sin sudo",
			bot(HELPER),
			28,
		),
		(
			Owner::Bot(HELPER),
			"Cada web se abre en un puerto libre, a partir del 3000",
			bot(HELPER),
			19,
		),
		(
			Owner::Bot(COMPASS),
			"Prefieres salir el viernes por la tarde.",
			bot(COMPASS),
			0,
		),
		(Owner::Bot(COMPASS), "Sales de Madrid.", bot(COMPASS), 12),
		(
			Owner::Bot(WATCH),
			"Los lunes hay copia de seguridad a las 4:00.",
			bot(WATCH),
			10,
		),
		(
			Owner::Bot(WATCH),
			"El pago tarda menos de 3 s en un día normal.",
			bot(WATCH),
			9,
		),
		(
			Owner::Bot(SCOUT),
			"Proyectos con respuesta en menos de una semana",
			bot(SCOUT),
			11,
		),
		(
			Owner::Bot(SCOUT),
			"Tareas que se entienden sin preguntar",
			bot(SCOUT),
			10,
		),
	];
	for (owner, text, source, days) in lines {
		let at = clock.at(-days, 8, 0);
		memory.write(owner, None, text, source, at).ok();
	}
	memory.changes.clear();
	memory.keeps = Keeps::Asks;
	let friday = (memory.says(person, "Los viernes no se sube nada a la tienda")).map(|it| it.id);
	let proposed = [
		(
			Owner::Bot(WATCH),
			None,
			"Avisa si un pago tarda más de 20 segundos",
			bot(WATCH),
		),
		(
			recipes,
			None,
			"Las hojas del PDF llevan 6 pasos como mucho",
			task(PDF),
		),
		(
			person,
			None,
			"Los botones, con icono y sin texto",
			task(PDF),
		),
		(
			person,
			friday,
			"Los viernes no se sube nada a ninguna web",
			bot(HELPER),
		),
	];
	for (owner, line, text, source) in proposed {
		let at = clock.today(8, 0);
		memory.learn(owner, line, text, source, at).ok();
	}
	memory
}
