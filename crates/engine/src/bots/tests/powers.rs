//! What a bot may do once the person takes it back, limits it or pauses the bot, and the ways around.

use super::*;
use crate::engine::{Message, State};

const SHOP: ProjectId = ProjectId(1);
const WEB: ProjectId = ProjectId(2);

fn opens(project: ProjectId) -> Power {
	Power::OpenTasks { project }
}

fn all(deed: Deed) -> Power {
	Power::Everywhere { deed }
}

fn given(per_day: Option<u32>) -> Leave {
	Leave::Given {
		since: SystemTime::now(),
		per_day,
	}
}

fn wants(power: Power, also: Vec<Power>, per_day: Option<u32>) -> Heard {
	Heard::Wants {
		title: "Abrir tareas sin preguntarte".into(),
		only: "Solo por errores de la tienda".into(),
		power,
		also,
		per_day,
		options: None,
	}
}

impl Open {
	/// One with two projects and a bot that may nothing yet.
	fn with_projects() -> Self {
		let project = |id: ProjectId, name: &str| {
			Arc::new(Project {
				id,
				name: name.into(),
				path: format!("/{name}").into(),
				look: crate::Look::ALL[0],
				origin: crate::Origin::Own,
				missing: false,
				git: false,
				tasks: Vec::new(),
			})
		};
		let world = crate::World {
			projects: vec![project(SHOP, "tienda"), project(WEB, "web")],
			..crate::World::default()
		};
		let mut open = Self::new(Engine::start(Data {
			world,
			..Data::default()
		}));
		open.send(helper());
		open.until(|open| open.world.bots.len() == 1);
		open.send(BotCommand::Open(HELPER));
		open.change(|inside| inside.helper = false);
		open
	}

	fn state<T: Send + 'static>(&self, ask: impl FnOnce(&mut State) -> T + Send + 'static) -> T {
		let (done, heard) = std::sync::mpsc::channel();
		let apply = Message::Apply(Box::new(move |state| done.send(ask(state)).unwrap()));
		self.engine.inbox.try_send(apply).unwrap();
		heard.recv_timeout(Duration::from_secs(5)).unwrap()
	}

	fn change(&self, change: impl FnOnce(&mut Inside) + Send + 'static) {
		self.state(move |state| {
			change(Arc::make_mut(
				state.data.bots.insides.get_mut(&HELPER).unwrap(),
			));
		});
	}

	fn lets(&self, power: Power, leave: Leave) {
		self.change(move |inside| inside.abilities.push(Ability::new("", Some(power), leave)));
	}

	fn inside(&self) -> Arc<Inside> {
		self.state(|state| state.inside(HELPER))
	}

	fn could(&self, power: Power) -> Verdict {
		self.state(move |state| state.bot_could(HELPER, &power, SystemTime::now()))
	}

	fn lower(&self, power: Power, hold: Hold) -> bool {
		self.state(move |state| state.take_back(HELPER, &power, hold, SystemTime::now()))
	}

	fn hold(&self, power: Power, hold: Hold) {
		self.send(BotCommand::Hold {
			bot: HELPER,
			what: Held::Power(power),
			hold,
		});
	}

	fn opens(&self, project: ProjectId, because: &'static str) -> Verdict {
		self.state(move |state| {
			let now = SystemTime::now();
			(state.bot_opens_task(HELPER, project, "Quitar el carrito", because, now)).0
		})
	}

	/// Says something, and gives the request that comes of it.
	fn asked(&mut self, what: &str) -> QuestionId {
		self.send(say(what));
		self.until(|open| open.bot(HELPER).state == BotState::Waiting);
		self.settle();
		let pieces = self.pieces(HELPER);
		let Some(Piece::Wants(request)) = pieces.last().map(|piece| &**piece) else {
			panic!("{pieces:?}");
		};
		request.id
	}

	fn give(&self, request: QuestionId, per_day: Option<u32>) {
		self.send(BotCommand::Give {
			bot: HELPER,
			request,
			given: true,
			per_day,
			answer: "Sí".into(),
		});
	}
}

#[test]
fn a_bot_only_lowers_what_it_may_do() {
	let open = Open::with_projects();
	open.lets(opens(SHOP), given(None));
	assert_eq!(open.could(opens(SHOP)), Verdict::Yes);
	assert!(open.lower(all(Deed::OpenTasks), Hold::Ask));
	assert_eq!(open.could(opens(SHOP)), Verdict::Ask);
	// What it never had is not there to be asked for.
	assert_eq!(open.could(opens(WEB)), Verdict::No);
	assert!(open.lower(opens(SHOP), Hold::Never));
	assert!(!open.lower(opens(SHOP), Hold::Ask), "that would be more");
	assert!(!open.lower(all(Deed::OpenTasks), Hold::Ask));
	assert_eq!(open.could(opens(SHOP)), Verdict::No);
	// Of all of them is also of the ones that are to come.
	assert!(open.lower(all(Deed::Run), Hold::Never));
	let later = Power::Run {
		project: ProjectId(9),
	};
	open.lets(later.clone(), given(None));
	assert_eq!(open.could(later), Verdict::No);
}

#[test]
fn the_one_of_astreo_reads_what_the_person_leaves_it() {
	let open = Open::with_projects();
	open.change(|inside| inside.helper = true);
	let reads = |project| Power::Read { project };
	assert_eq!(open.could(reads(SHOP)), Verdict::Yes);
	assert!(open.lower(reads(SHOP), Hold::Never));
	assert_eq!(open.could(reads(SHOP)), Verdict::No);
	assert_eq!(open.could(reads(WEB)), Verdict::Yes);
	// What it runs there would read it.
	open.lets(Power::Run { project: SHOP }, given(None));
	assert_eq!(open.could(Power::Run { project: SHOP }), Verdict::No);

	assert!(open.lower(all(Deed::Read), Hold::Ask));
	assert_eq!(open.could(reads(WEB)), Verdict::Ask);
	assert_eq!(open.could(reads(SHOP)), Verdict::No);
	assert_eq!(open.could(opens(WEB)), Verdict::Ask);
	assert!(open.lower(all(Deed::OpenTasks), Hold::Never));
	assert_eq!(open.could(opens(WEB)), Verdict::No);
}

#[test]
fn by_hand_it_can_be_asked_about_again_and_never_given() {
	let mut open = Open::with_projects();
	open.lets(opens(SHOP), given(None));
	open.change(|inside| {
		let said = Ability::new("Hacer pedidos de prueba", None, given(None));
		inside.abilities.push(said);
	});
	open.hold(opens(SHOP), Hold::Never);
	assert_eq!(open.could(opens(SHOP)), Verdict::No);
	open.hold(opens(SHOP), Hold::Ask);
	assert_eq!(open.could(opens(SHOP)), Verdict::Ask);
	open.send(BotCommand::Hold {
		bot: HELPER,
		what: Held::Said("Hacer pedidos de prueba".into()),
		hold: Hold::Never,
	});
	open.settle();
	assert_eq!(open.insides[&HELPER].abilities[1].leave, Leave::Never);
}

#[test]
fn a_request_that_was_on_the_screen_ends_when_it_is_taken_back() {
	for (taken, hold) in [
		(opens(WEB), Hold::Never),
		(all(Deed::OpenTasks), Hold::Ask),
		(all(Deed::OpenTasks), Hold::Never),
	] {
		let mut open = Open::with_projects();
		open.mind([vec![
			text("¿Las abro yo?"),
			wants(opens(SHOP), vec![opens(WEB)], None),
		]]);
		let request = open.asked("Hola");
		open.hold(taken.clone(), hold);
		open.until(|open| open.bot(HELPER).state == BotState::Calm);
		// The window of the person may not have heard of it yet.
		open.give(request, None);
		for project in [SHOP, WEB] {
			assert_eq!(
				open.could(opens(project)),
				Verdict::No,
				"{taken:?} {hold:?}"
			);
		}
		assert!(open.inside().brings.is_none());
	}
}

#[test]
fn a_yes_for_one_time_goes_with_what_is_taken_back() {
	let open = Open::with_projects();
	open.lets(opens(SHOP), Leave::Ask);
	open.change(|inside| inside.once.push(opens(SHOP)));
	assert_eq!(open.could(opens(SHOP)), Verdict::YesOnce);
	open.lower(all(Deed::OpenTasks), Hold::Ask);
	assert_eq!(open.could(opens(SHOP)), Verdict::Ask);
}

#[test]
fn what_it_was_let_do_for_something_says_why_and_is_counted() {
	let mut open = Open::with_projects();
	open.mind([vec![
		text("¿Las abro yo?"),
		wants(opens(SHOP), vec![opens(WEB)], Some(3)),
	]]);
	let request = open.asked("Hola");
	open.give(request, Some(2));
	open.until(|open| open.bot(HELPER).state != BotState::Waiting);
	let inside = open.inside();
	for ability in &inside.abilities {
		assert_eq!(ability.only, "Solo por errores de la tienda");
	}
	assert_eq!(open.opens(SHOP, " "), Verdict::Ask, "it does not say why");
	assert_eq!(open.opens(SHOP, "El pago falla"), Verdict::Yes);
	assert_eq!(open.opens(WEB, "El pago falla"), Verdict::Yes);
	assert_eq!(
		open.opens(SHOP, "El pago falla"),
		Verdict::Ask,
		"it was let do two a day, and not two in each project"
	);
	// What is left once it is lowered is for anything, since the person sees each one.
	open.lower(opens(SHOP), Hold::Ask);
	assert!(open.inside().abilities[0].only.is_empty());
}

#[test]
fn what_is_not_its_thing_is_kept_and_never_asked_for() {
	let mut open = Open::with_projects();
	open.change(|inside| inside.making = true);
	let never = |text: &str, power| Ability::new(text, power, Leave::Never);
	let about = |never| Heard::AboutMe {
		name: "Vigía".into(),
		purpose: "La tienda".into(),
		sentence: "Mirar la tienda".into(),
		never,
	};
	open.mind([
		vec![
			about(vec![never("Escribir a tus clientes", None)]),
			text("Bien."),
		],
		vec![
			about(vec![
				never("Cambiar el código", Some(all(Deed::OpenTasks))),
				never("Comprar", None),
			]),
			text("¿Las abro yo?"),
			wants(opens(SHOP), Vec::new(), None),
		],
	]);
	open.send(say("Hola"));
	open.until(|open| open.bot(HELPER).last == "Bien");
	open.send(say("Otra cosa"));
	open.until(|open| open.bot(HELPER).last == "¿Las abro yo?");
	open.settle();
	assert!(
		open.pieces(HELPER)
			.iter()
			.all(|piece| !matches!(**piece, Piece::Wants(_)))
	);
	let inside = open.inside();
	let texts: Vec<&str> = inside.abilities.iter().map(|it| &*it.text).collect();
	assert_eq!(texts, ["Cambiar el código", "Comprar"]);
	open.lets(opens(SHOP), given(None));
	assert_eq!(open.could(opens(SHOP)), Verdict::No);
}

#[test]
fn what_nothing_does_yet_is_never_offered() {
	let mut open = Open::with_projects();
	let tool = Power::Tool {
		name: "calendar".into(),
	};
	open.mind([vec![
		text("¿Lo uso?"),
		wants(tool.clone(), vec![all(Deed::Run)], None),
	]]);
	open.send(say("Hola"));
	open.until(|open| open.bot(HELPER).last == "¿Lo uso?");
	assert_ne!(open.bot(HELPER).state, BotState::Waiting);
	assert_eq!(open.could(tool), Verdict::No);
}

#[test]
fn a_paused_bot_does_nothing_until_the_person_wakes_it() {
	let mut open = Open::with_projects();
	let turns = open.mind([vec![text("Todo bien.")], vec![text("Aquí estoy.")]]);
	open.send(BotCommand::AddJob {
		bot: HELPER,
		job: job("pagos", Schedule::Every { minutes: 60 }),
	});
	open.send(BotCommand::Pause {
		bot: HELPER,
		paused: true,
	});
	open.until(|open| open.bot(HELPER).state == BotState::Paused);
	// It would have been due many times.
	let later = SystemTime::now() + 30 * DAY;
	open.state(move |state| state.run_due(later));
	assert!(open.inside().jobs[0].next.is_none());
	open.send(BotCommand::ChangeJob {
		bot: HELPER,
		job: open.inside().jobs[0].id,
		change: JobChange::When(Schedule::Every { minutes: 30 }),
	});
	assert!(open.inside().jobs[0].next.is_none(), "it still rests");

	open.send(BotCommand::Pause {
		bot: HELPER,
		paused: false,
	});
	open.until(|open| open.bot(HELPER).state == BotState::Calm);
	assert!(open.inside().jobs[0].next.unwrap() > SystemTime::now());
	open.settle();
	assert!(
		turns.try_recv().is_err(),
		"nothing of before was left to do"
	);

	open.send(BotCommand::Pause {
		bot: HELPER,
		paused: true,
	});
	open.until(|open| open.bot(HELPER).state == BotState::Paused);
	open.send(say("¿Estás?"));
	open.until(|open| open.bot(HELPER).last == "Todo bien");
	assert!(!open.inside().paused);
	assert_eq!(turns.recv_blocking().unwrap().why, Why::Person);
}

#[test]
fn a_paused_bot_is_still_paused_another_day() {
	let temp = Temp::new("paused");
	let mut open = temp.open();
	open.send(helper());
	open.send(BotCommand::Pause {
		bot: HELPER,
		paused: true,
	});
	open.until(|open| {
		let bot = open.world.bots.first();
		bot.is_some_and(|bot| bot.state == BotState::Paused)
	});
	open.close();
	let mut open = temp.open();
	open.until(|open| !open.world.bots.is_empty());
	assert_eq!(open.bot(HELPER).state, BotState::Paused);
	assert!(open.inside().paused);
}
