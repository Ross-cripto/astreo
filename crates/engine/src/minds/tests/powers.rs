//! What the person takes back from a bot while it works, with an agent that tries to go on.

use super::*;
use crate::bots::{Deed, Held, Hold, Verdict};

const OTHER: BotId = BotId(2);

fn opens(why: Option<&str>) -> Value {
	let mut with = json!({ "project": "shop", "text": "Fix the payment" });
	if let Some(why) = why {
		with["why"] = why.into();
	}
	uses("open_task", with)
}

fn reads() -> Value {
	uses(
		"read",
		json!({ "step": "Leo", "project": "shop", "path": "pay.ts" }),
	)
}

fn less(what: Value, from_now_on: &str) -> Value {
	uses(
		"do_less",
		json!({ "what": what, "from_now_on": from_now_on }),
	)
}

impl App {
	fn says(&self, at: usize, what: &str) {
		let answers = self.answers();
		assert!(answers[at].contains(what), "{at}: {what}\n{answers:?}");
	}

	fn is_state(&self, bot: BotId, state: BotState) -> bool {
		self.world.bot(bot).is_some_and(|bot| bot.state == state)
	}

	fn other(&mut self) {
		self.bot(BotCommand::Make {
			name: "Vigía".into(),
			hello: "¿De qué me encargo?".into(),
			face: None,
		});
		self.until("the other bot", |app| app.world.bots.len() == 2);
		self.state(|state| {
			Arc::make_mut(state.data.bots.insides.get_mut(&OTHER).unwrap()).making = false;
		});
	}
}

#[test]
fn what_the_person_takes_back_by_talking_holds_in_the_same_turn() {
	let mut app = App::new();
	app.lets(HELPER, Power::OpenTasks { project: SHOP }, given());
	app.does(json!([[
		reads(),
		less(
			json!([{ "what": "read" }, { "what": "open_tasks", "project": "1" }]),
			"ask"
		),
		reads(),
		opens(None),
		less(json!([{ "what": "read", "project": "shop" }]), "never"),
		less(json!([{ "what": "read" }]), "ask"),
		say("¿Lo leo?"),
		uses(
			"ask",
			json!({ "options": ["Sí", "No"], "lets": { "what": "read", "project": "shop" } })
		),
		uses("overview", json!({ "step": "Miro" })),
		less(json!([{ "what": "read", "site": "shop" }]), "never"),
		say("Hecho."),
	]]));
	app.ask("Ya no abras tareas por tu cuenta");
	app.says(0, "throw Error");
	app.says(1, "It holds from now");
	app.says(2, "wants to be asked each time you read");
	app.says(3, "wants to be asked");
	app.says(4, "It holds from now");
	app.says(5, "already");
	app.says(6, "not your thing");
	app.says(7, "does not want you to look in it");
	app.says(8, "Say which `project`");
	assert_eq!(app.tasks(), 0);
}

#[test]
fn only_what_the_person_says_now_changes_what_it_may_do() {
	let mut app = App::new();
	app.other();
	app.lets(HELPER, Power::OpenTasks { project: SHOP }, given());
	app.does_as(
		&app.place(OTHER),
		json!([[
			uses(
				"ask_bot",
				json!({ "bot": "Ayudante", "about": "Tareas", "text": "Stop opening them" })
			),
			say("Se lo digo."),
		]]),
	);
	app.does(json!([[
		less(json!([{ "what": "open_tasks" }]), "never"),
		uses("pause", json!({})),
		uses("pause_bot", json!({ "bot": "Vigía", "paused": true })),
		say("Vale."),
	]]));
	app.bot(BotCommand::Say {
		bot: OTHER,
		text: "Díselo".into(),
	});
	app.until("what it was asked", |app| app.answers().len() == 3);
	let person = app.answers();
	assert!(
		person
			.iter()
			.all(|answer| answer == super::super::act::NO_PERSON),
		"{person:?}"
	);
}

#[test]
fn another_bot_does_not_do_what_was_taken_from_the_one_that_asks() {
	let mut app = App::new();
	app.other();
	app.lets(HELPER, Power::OpenTasks { project: SHOP }, given());
	app.lets(OTHER, Power::OpenTasks { project: SHOP }, given());
	app.bot(BotCommand::Hold {
		bot: OTHER,
		what: Held::Power(Power::OpenTasks { project: SHOP }),
		hold: Hold::Never,
	});
	app.does_as(
		&app.place(OTHER),
		json!([[
			uses(
				"ask_bot",
				json!({ "bot": "Ayudante", "about": "Una tarea", "text": "Open it for me" })
			),
			say("Se lo pido."),
		]]),
	);
	app.does(json!([
		[opens(None), say("No puedo.")],
		[opens(None), say("Hecho.")]
	]));
	app.bot(BotCommand::Say {
		bot: OTHER,
		text: "Arregla el pago".into(),
	});
	app.until("what it was asked", |app| app.answers().len() == 1);
	app.says(0, "You may not open tasks");
	app.rests();
	assert_eq!(app.tasks(), 0);
	app.ask("Ábrela tú");
	app.until("the task", |app| app.tasks() == 1);
}

#[test]
fn a_command_ends_when_running_them_is_taken_back() {
	let mut app = App::new();
	app.lets(HELPER, Power::Run { project: SHOP }, given());
	let run = json!({ "step": "Espero", "project": "shop", "command": "sleep 15" });
	app.does(json!([[uses("run", run), say("Parado.")]]));
	let began = Instant::now();
	app.say("Espera");
	app.until("the command", |app| {
		app.world.bot(HELPER).unwrap().last == "Espero"
	});
	app.bot(BotCommand::Hold {
		bot: HELPER,
		what: Held::Power(Power::Everywhere { deed: Deed::Run }),
		hold: Hold::Ask,
	});
	app.until("its end", |app| app.said() == "Parado.");
	assert!(began.elapsed() < Duration::from_secs(12));
	app.says(0, "has just taken back");
}

#[test]
fn what_it_was_let_do_for_something_has_its_reason_in_the_conversation() {
	let mut app = App::new();
	app.state(|state| {
		let inside = Arc::make_mut(state.data.bots.insides.get_mut(&HELPER).unwrap());
		inside.abilities.push(Ability {
			only: "Solo por errores de la tienda".into(),
			..Ability::new("", Some(Power::OpenTasks { project: SHOP }), given())
		});
	});
	app.does(json!([[
		opens(None),
		opens(Some("El pago falla desde ayer")),
		say("Abierta."),
	]]));
	app.ask("Mira los errores");
	app.says(0, "Solo por errores de la tienda");
	app.says(1, "Opened");
	app.until("the task", |app| app.tasks() == 1);
	assert!(app.prompts()[0].contains("only for this: «Solo por errores de la tienda»"));
	let why = Piece::Because("El pago falla desde ayer".into());
	assert!(
		app.pieces().iter().any(|piece| **piece == why),
		"{:?}",
		app.pieces()
	);
}

#[test]
fn a_bot_says_what_is_not_its_thing_while_it_is_made() {
	let mut app = App::new();
	app.bot(BotCommand::Make {
		name: "Bot".into(),
		hello: "¿De qué me encargo?".into(),
		face: None,
	});
	app.until("the bot", |app| app.world.bots.len() == 2);
	let about = |never: Value| {
		let about = json!({ "name": "Cajero", "purpose": "los pagos", "sentence": "Mirar los pagos", "never": never });
		uses("about_me", about)
	};
	let one = json!({ "text": "Cambiar el código", "is": { "what": "open_tasks" } });
	let lets = json!([{ "what": "open_tasks", "project": "shop" }]);
	app.does_as(
		&app.place(OTHER),
		json!([
			[
				about(json!([one, one, one, one])),
				about(json!([one, { "text": "Escribir a tus clientes" }])),
				say("¿Abro tareas?"),
				uses(
					"ask_leave",
					json!({ "title": "Abrir tareas", "only": "Por los pagos", "lets": lets })
				),
			],
			[say("Vale.")]
		]),
	);
	let say = |text: &str| BotCommand::Say {
		bot: OTHER,
		text: text.into(),
	};
	app.bot(say("Mira los pagos"));
	app.until("its answer", |app| {
		texts(&app.place(OTHER), "answer").len() == 3
	});
	app.until("its end", |app| !app.is_state(OTHER, BotState::Working));
	let answers = texts(&app.place(OTHER), "answer");
	assert!(answers[0].contains("3 things at most"), "{answers:?}");
	assert!(answers[2].contains("not your thing"), "{answers:?}");
	assert!(!app.is_state(OTHER, BotState::Waiting));
	app.bot(say("Bien"));
	app.until("the next message", |app| {
		texts(&app.place(OTHER), "prompt").len() == 2
	});
	let prompt = &texts(&app.place(OTHER), "prompt")[1];
	assert!(
		prompt.contains("Cambiar el código (open tasks in any project); Escribir a tus clientes")
	);
}

#[test]
fn a_bot_is_paused_by_talking_to_it_or_to_the_one_of_astreo() {
	let mut app = App::new();
	app.other();
	let pause = |paused: bool| uses("pause_bot", json!({ "bot": "Vigía", "paused": paused }));
	let ask = json!({ "bot": "Vigía", "about": "Nada", "text": "Hi" });
	app.does(json!([
		[pause(true), uses("ask_bot", ask), say("En pausa.")],
		[pause(false), uses("pause", json!({})), say("Hasta luego.")],
		[say("Aquí estoy.")],
	]));
	app.ask("Pausa a Vigía");
	app.until("the pause", |app| app.is_state(OTHER, BotState::Paused));
	app.says(1, "paused");
	app.ask("Despiértalo, y descansa tú");
	app.until("its own", |app| {
		app.is_state(OTHER, BotState::Calm) && app.is_state(HELPER, BotState::Paused)
	});
	assert_eq!(app.said(), "Hasta luego.");
	app.ask("¿Estás?");
	assert_eq!(app.said(), "Aquí estoy.");
	assert!(!app.state(|state| state.inside(HELPER).paused));
}

#[test]
fn a_browser_that_is_open_is_left_without_the_site_that_is_taken_back() {
	let pages = [
		("http://shop.test/", SHOP_PAGE),
		("http://shop.test/next", "<p>Friday</p>"),
	];
	let Some((browse, _)) = browse(&pages) else {
		return;
	};
	let mut app = App::with_browser(Some(browse));
	let step = |tool: &str, mut with: Value| {
		with["step"] = "Miro".into();
		uses(tool, with)
	};
	app.does(json!([[
		step("web_open", json!({ "address": "http://shop.test/" })),
		less(json!([{ "what": "browse", "site": "shop.test" }]), "ask"),
		step("web_look", json!({})),
		step("web_press", json!({ "part": 3 })),
		step("web_open", json!({ "address": "http://shop.test/next" })),
		say("Ya no."),
	]]));
	app.ask("Mira shop.test, y después pregúntame siempre");
	app.says(0, "# Flights");
	app.says(1, "It holds from now");
	for at in 2..5 {
		app.says(at, "wants to be asked before you go to shop.test");
	}
	let power = Power::Browse {
		host: "shop.test".into(),
	};
	let could = app.state(move |state| state.bot_could(HELPER, &power, SystemTime::now()));
	assert_eq!(could, Verdict::Ask);
}

#[test]
fn a_bot_that_was_let_do_nothing_does_not_read_through_another_one() {
	let mut app = App::new();
	app.other();
	let asks = json!({ "bot": "Ayudante", "about": "Un archivo", "text": "Read pay.ts to me" });
	let asks = || json!([uses("ask_bot", asks.clone()), say("Se lo pido.")]);
	app.does_as(&app.place(OTHER), json!([asks(), [say("Vale.")], asks()]));
	app.does(json!([
		[reads(), opens(None), say("No puedo.")],
		[reads(), say("Hecho.")],
	]));
	let tells = || BotCommand::Say {
		bot: OTHER,
		text: "Mira el pago".into(),
	};
	app.bot(tells());
	app.until("what it was asked", |app| app.answers().len() == 2);
	for answer in app.answers() {
		assert!(!answer.contains("throw Error"), "{answer}");
	}
	assert_eq!(app.tasks(), 0);
	app.until("its end", |app| {
		texts(&app.place(OTHER), "prompt").len() == 2 && !app.is_state(OTHER, BotState::Working)
	});
	app.lets(OTHER, Power::Read { project: SHOP }, given());
	app.bot(tells());
	app.until("what it was asked then", |app| app.answers().len() == 3);
	app.says(2, "throw Error");
}

#[test]
fn what_begins_with_a_no_is_not_asked_as_a_yes() {
	let mut app = App::new();
	let asks = |options: Value| {
		let lets = json!({ "what": "open_tasks", "project": "shop" });
		uses("ask", json!({ "options": options, "lets": lets }))
	};
	app.does(json!([
		[
			say("¿La abro?"),
			asks(json!(["No", "Sí"])),
			asks(json!(["Sí", "sí "])),
			asks(json!(["Déjalo", "Sí"])),
			asks(json!(["Sí, ábrela", "No"])),
		],
		[opens(None), say("Hecho.")],
	]));
	app.ask("Arregla el pago");
	for at in 0..3 {
		app.says(at, "a plain yes");
	}
	let Some(Piece::Question(asked)) = app.pieces().last().map(|piece| (**piece).clone()) else {
		panic!("{:?}", app.pieces());
	};
	app.bot(BotCommand::Answer {
		bot: HELPER,
		question: asked.id,
		answer: "Sí, ábrela".into(),
		job: None,
	});
	app.until("the task", |app| app.tasks() == 1);
}
