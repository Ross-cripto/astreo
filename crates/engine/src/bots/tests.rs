use std::{
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime},
};

use async_channel::Receiver;

use super::*;
use crate::{
	Bot, BotState, Command, Data, Engine, JobId, LineId, Project, ProjectId, Update,
	browser::{Hands, Page, Sight},
};

mod left;
mod powers;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// An engine, and the last it told of each thing.
struct Open {
	engine: Engine,
	updates: Receiver<Update>,
	world: Arc<crate::World>,
	insides: std::collections::HashMap<BotId, Arc<Inside>>,
	talks: std::collections::HashMap<BotId, Arc<Talk>>,
	memory: Arc<Memory>,
}

impl Open {
	fn new((engine, updates): (Engine, Receiver<Update>)) -> Self {
		Self {
			engine,
			updates,
			world: Arc::default(),
			insides: Default::default(),
			talks: Default::default(),
			memory: Arc::default(),
		}
	}

	/// One with a bot, the first there is.
	fn with_helper() -> Self {
		let mut open = Self::new(Engine::start(Data::default()));
		open.send(helper());
		open.until(|open| open.world.bots.len() == 1);
		open
	}

	fn send(&self, command: BotCommand) {
		self.engine.send(Command::Bot(command));
	}

	fn mind(&self, lines: impl IntoIterator<Item = Vec<Heard>>) -> Receiver<Turn> {
		let (mind, turns) = Scripted::new(lines, Duration::ZERO);
		self.engine.set_mind(Arc::new(mind));
		turns
	}

	fn until(&mut self, seen: impl Fn(&Self) -> bool) {
		let limit = SystemTime::now() + Duration::from_secs(5);
		while !seen(self) {
			assert!(SystemTime::now() < limit, "it never happened");
			match self.updates.try_recv() {
				Ok(Update::World(world)) => self.world = world,
				Ok(Update::Bot(bot, inside)) => drop(self.insides.insert(bot, inside)),
				Ok(Update::Talk(bot, talk)) => drop(self.talks.insert(bot, talk)),
				Ok(Update::Memory(memory)) => self.memory = memory,
				Ok(Update::Failed(failure)) => panic!("{failure:?}"),
				Ok(Update::Started(task)) => panic!("the person was taken to {task:?}"),
				Ok(_) => {}
				Err(_) => std::thread::sleep(Duration::from_millis(1)),
			}
		}
	}

	/// Waits for the engine to have done all it was asked.
	fn settle(&mut self) {
		let (done, heard) = std::sync::mpsc::channel();
		let apply = crate::engine::Message::Apply(Box::new(move |_| done.send(()).unwrap()));
		self.engine.inbox.try_send(apply).unwrap();
		heard.recv_timeout(Duration::from_secs(5)).unwrap();
		let mut left = self.updates.len();
		while left > 0 {
			let before = self.updates.len();
			self.until(|open| open.updates.len() < before);
			left = left.saturating_sub(before - self.updates.len());
		}
	}

	fn bot(&self, bot: BotId) -> &Bot {
		self.world.bot(bot).unwrap()
	}

	fn pieces(&self, bot: BotId) -> Vec<Arc<Piece>> {
		match self.talks.get(&bot).and_then(|talk| talk.said.last()) {
			Some(said) => match &said.what {
				What::Bot { pieces } => pieces.clone(),
				What::Person { .. } => Vec::new(),
			},
			None => Vec::new(),
		}
	}

	fn state<T: Send + 'static>(
		&self,
		ask: impl FnOnce(&mut crate::engine::State) -> T + Send + 'static,
	) -> T {
		let (done, heard) = std::sync::mpsc::channel();
		let apply = crate::engine::Message::Apply(Box::new(move |state| {
			done.send(ask(state)).unwrap();
		}));
		self.engine.inbox.try_send(apply).unwrap();
		heard.recv_timeout(Duration::from_secs(5)).unwrap()
	}

	/// The bot that is at work asks the other one, which goes on with it.
	fn asks_the_other(&self) {
		self.state(|state| {
			let number = state.bots.turns[&HELPER].number;
			let asks = Heard::AskBot {
				bot: BotId(2),
				about: "El precio".into(),
				text: "¿A cuánto está?".into(),
			};
			state.hear_bot(HELPER, number, asks, SystemTime::now());
			assert!(state.bots.turns.contains_key(&BotId(2)));
		});
	}

	/// Gives it a task, which is the first one that it has.
	fn adds(&mut self, job: NewJob) -> JobId {
		self.send(BotCommand::AddJob { bot: HELPER, job });
		self.until(|open| (open.insides.get(&HELPER)).is_some_and(|it| !it.jobs.is_empty()));
		self.insides[&HELPER].jobs[0].id
	}

	fn close(self) {
		drop(self.engine);
		// The channel closes once the database is free.
		while self.updates.recv_blocking().is_ok() {}
	}
}

/// It begins what it is told and nothing comes of it.
struct NeverEnds;

impl Mind for NeverEnds {
	fn think(&self, _: Turn, _: Voice) {}

	fn stop(&self, _: BotId) {}
}

const HELPER: BotId = BotId(1);

fn helper() -> BotCommand {
	BotCommand::Helper {
		name: "Ayudante".into(),
		purpose: "Lo que le pidas".into(),
		hello: "¿Por dónde empezamos?".into(),
	}
}

fn text(text: &str) -> Heard {
	Heard::Text(text.into())
}

fn say(text: &str) -> BotCommand {
	BotCommand::Say {
		bot: HELPER,
		text: text.into(),
	}
}

fn job(name: &str, when: Schedule) -> NewJob {
	NewJob {
		name: name.into(),
		what: format!("do {name}"),
		when,
		view: View::Sentence,
		tells: Tells::Always,
		runs: Vec::new(),
	}
}

struct Temp(PathBuf);

impl Temp {
	fn new(name: &str) -> Self {
		let folder =
			std::env::temp_dir().join(format!("astreo-bots-{name}-{}", std::process::id()));
		std::fs::remove_dir_all(&folder).ok();
		std::fs::create_dir_all(&folder).unwrap();
		Self(folder)
	}

	fn open(&self) -> Open {
		Open::new(Engine::open(&self.0.join("astreo.db")).unwrap())
	}
}

impl Drop for Temp {
	fn drop(&mut self) {
		std::fs::remove_dir_all(&self.0).ok();
	}
}

#[test]
fn there_is_one_bot_from_the_start_and_it_stays() {
	let mut open = Open::with_helper();
	open.send(helper());
	open.send(BotCommand::Remove(HELPER));
	open.send(BotCommand::Make {
		name: "Vigía".into(),
		hello: "¿De qué me encargo?".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	assert!(open.insides[&HELPER].helper);
	assert_eq!(open.bot(HELPER).last, "¿Por dónde empezamos?");
	assert!(open.insides[&BotId(2)].making);
	assert_ne!(open.bot(BotId(2)).shape, open.bot(HELPER).shape);
	open.send(BotCommand::Remove(BotId(2)));
	open.until(|open| open.world.bots.len() == 1);
}

#[test]
fn what_it_says_is_written_as_it_comes_and_ends_in_its_row() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Open(HELPER));
	let turns = open.mind([vec![
		Heard::Doing("Mirando la web".into()),
		text("Está "),
		text("bien. Nada que hacer."),
		Heard::Did {
			text: "Abrir la web".into(),
			seconds: 2.,
			command: Some("curl -I example.com".into()),
			good: true,
		},
	]]);
	open.send(say("  ¿Cómo está la web?  "));
	open.until(|open| open.bot(HELPER).last == "Mirando la web");
	assert_eq!(open.bot(HELPER).state, BotState::Working);
	open.until(|open| open.bot(HELPER).last == "Está bien");
	// The person was looking, so it has nothing new for them.
	assert_eq!(open.bot(HELPER).state, BotState::Calm);
	let pieces = open.pieces(HELPER);
	assert_eq!(*pieces[0], Piece::Text("Está bien. Nada que hacer.".into()));
	assert!(matches!(&*pieces[1], Piece::Steps(steps) if steps.did.len() == 1));
	assert_eq!(open.insides[&HELPER].commands.len(), 1);
	let turn = turns.recv_blocking().unwrap();
	assert_eq!(
		(turn.text.as_text().unwrap(), turn.why),
		("¿Cómo está la web?", Why::Person)
	);
}

#[test]
fn what_it_finds_while_nobody_looks_is_news() {
	let mut open = Open::with_helper();
	open.mind([vec![text("Ha bajado a 62 €. Es lo más barato.")]]);
	open.send(say("Mira los vuelos"));
	open.until(|open| open.bot(HELPER).state == BotState::News);
	let brings = open.insides[&HELPER].brings.clone().unwrap();
	assert_eq!(brings.title, "Ha bajado a 62 €");
	open.send(BotCommand::Open(HELPER));
	open.until(|open| open.insides[&HELPER].brings.is_none());
	open.until(|open| open.bot(HELPER).state == BotState::Calm);
}

#[test]
fn a_bot_gets_an_ability_only_from_the_person() {
	let project = ProjectId(1);
	let power = Power::OpenTasks { project };
	let world = crate::World {
		projects: vec![Arc::new(Project {
			id: project,
			name: "tienda".into(),
			path: "/tienda".into(),
			look: crate::Look::ALL[0],
			origin: crate::Origin::Own,
			missing: false,
			git: false,
			tasks: Vec::new(),
		})],
		..crate::World::default()
	};
	let mut open = Open::new(Engine::start(Data {
		world,
		..Data::default()
	}));
	open.send(helper());
	open.until(|open| open.world.bots.len() == 1);
	open.send(BotCommand::Open(HELPER));
	let wants = || {
		vec![
			text("¿Abro yo las tareas?"),
			Heard::Wants {
				title: "Abrir tareas en tienda".into(),
				only: "Solo por errores de la tienda".into(),
				power: Power::OpenTasks { project },
				also: Vec::new(),
				per_day: Some(3),
				options: None,
			},
		]
	};
	open.mind([wants(), Vec::new(), wants()]);

	let verdict = |open: &Open| {
		let (done, heard) = std::sync::mpsc::channel();
		let asked = power.clone();
		let apply = crate::engine::Message::Apply(Box::new(move |state| {
			done.send(state.bot_may(HELPER, &asked, SystemTime::now()))
				.unwrap();
		}));
		open.engine.inbox.try_send(apply).unwrap();
		heard.recv_timeout(Duration::from_secs(5)).unwrap()
	};
	let opens = |open: &Open| {
		let (done, heard) = std::sync::mpsc::channel();
		let apply = crate::engine::Message::Apply(Box::new(move |state| {
			let title = "Quitar el carrito viejo";
			let (verdict, _) =
				state.bot_opens_task(HELPER, project, title, "Falla", SystemTime::now());
			done.send(verdict).unwrap();
		}));
		open.engine.inbox.try_send(apply).unwrap();
		heard.recv_timeout(Duration::from_secs(5)).unwrap()
	};
	let give = |id, given| BotCommand::Give {
		bot: HELPER,
		request: QuestionId(id),
		given,
		per_day: Some(1),
		answer: "Sí".into(),
	};

	open.send(say("Hola"));
	open.until(|open| open.bot(HELPER).state == BotState::Waiting);
	assert_eq!(open.bot(HELPER).last, "¿Abro yo las tareas?");
	assert_eq!(verdict(&open), Verdict::Ask, "the one of Astreo asks");
	open.send(give(1, false));
	assert_eq!(verdict(&open), Verdict::Ask);
	// It was answered, so a second answer is nobody's.
	open.send(give(1, true));
	assert_eq!(verdict(&open), Verdict::Ask);

	open.until(|open| open.bot(HELPER).state == BotState::Calm);
	open.send(say("Otra vez"));
	open.until(|open| open.bot(HELPER).state == BotState::Waiting);
	open.send(give(2, true));
	assert_eq!(opens(&open), Verdict::Yes);
	assert_eq!(opens(&open), Verdict::Ask, "one a day");
	open.settle();
	let [task] = &open.world.project(project).unwrap().tasks[..] else {
		panic!("there is one task");
	};
	assert_eq!(task.title, "Quitar el carrito viejo");
}

#[test]
fn a_yes_is_for_one_time() {
	let mut open = Open::with_helper();
	let power = Power::Browse {
		host: "example.com".into(),
	};
	open.engine
		.inbox
		.try_send(crate::engine::Message::Apply(Box::new({
			let power = power.clone();
			move |state| {
				let inside = state.data.bots.insides.get_mut(&HELPER).unwrap();
				Arc::make_mut(inside).abilities.push(Ability::new(
					"Mirar la web",
					Some(power),
					Leave::Ask,
				));
			}
		})))
		.unwrap();
	open.mind([vec![
		text("¿Entro?"),
		Heard::Question {
			options: vec!["Entra".into(), "No".into()],
			power: Some(power.clone()),
			job: None,
			bot: None,
			agent: None,
		},
	]]);
	open.send(say("Mira"));
	open.until(|open| open.bot(HELPER).state == BotState::Waiting);
	open.engine.set_mind(Arc::new(NeverEnds));
	open.send(BotCommand::Answer {
		bot: HELPER,
		question: QuestionId(1),
		answer: "Entra".into(),
		job: None,
	});
	let (done, heard) = std::sync::mpsc::channel();
	let apply = crate::engine::Message::Apply(Box::new(move |state| {
		let now = SystemTime::now();
		let both = [(); 2].map(|()| state.bot_may(HELPER, &power, now));
		done.send(both).unwrap();
	}));
	open.engine.inbox.try_send(apply).unwrap();
	let both: [Verdict; 2] = heard.recv_timeout(Duration::from_secs(5)).unwrap();
	assert_eq!(both, [Verdict::YesOnce, Verdict::Ask]);
}

#[test]
fn what_was_missed_while_closed_is_done_once() {
	let temp = Temp::new("missed");
	let mut open = temp.open();
	open.send(helper());
	open.send(BotCommand::AddJob {
		bot: HELPER,
		job: job("mirar", Schedule::Every { minutes: 10 }),
	});
	open.until(|open| open.insides.get(&HELPER).is_some_and(|i| i.jobs.len() == 1));
	// As if Astreo had been closed for three days.
	let (done, heard) = std::sync::mpsc::channel();
	let apply = crate::engine::Message::Apply(Box::new(move |state| {
		let inside = state.data.bots.insides.get_mut(&HELPER).unwrap();
		let job = &mut Arc::make_mut(inside).jobs[0];
		Arc::make_mut(job).next = Some(SystemTime::now() - 3 * DAY);
		done.send(()).unwrap();
	}));
	open.engine.inbox.try_send(apply).unwrap();
	heard.recv().unwrap();
	open.close();

	let mut open = temp.open();
	open.until(|open| open.insides.contains_key(&HELPER));
	let turns = open.mind([vec![text("Todo bien.")]]);
	open.until(|open| open.insides[&HELPER].jobs[0].runs.len() == 1);
	open.settle();
	assert_eq!(turns.len(), 1);
	assert!(matches!(turns.try_recv().unwrap().why, Why::Job(_)));
	assert!(open.insides[&HELPER].jobs[0].next.unwrap() > SystemTime::now());
	open.close();

	// And it is not done again at the next start.
	let mut open = temp.open();
	open.until(|open| open.insides.contains_key(&HELPER));
	let turns = open.mind([]);
	open.settle();
	assert!(turns.is_empty());
	assert_eq!(open.insides[&HELPER].jobs[0].runs.len(), 1);
}

#[test]
fn a_task_is_done_when_its_time_comes() {
	let mut open = Open::with_helper();
	let turns = open.mind([]);
	open.send(BotCommand::AddJob {
		bot: HELPER,
		job: job(
			"mirar",
			Schedule::Daily {
				at: Hour::new(3, 0),
			},
		),
	});
	let (done, heard) = std::sync::mpsc::channel();
	let apply = crate::engine::Message::Apply(Box::new(move |state| {
		let inside = state.data.bots.insides.get_mut(&HELPER).unwrap();
		let job = &mut Arc::make_mut(inside).jobs[0];
		Arc::make_mut(job).next = Some(SystemTime::now() + Duration::from_millis(30));
		state.handle_bots(BotCommand::AddJob {
			bot: HELPER,
			job: super::tests::job("otra", Schedule::OnDemand),
		});
		done.send(()).unwrap();
	}));
	open.engine.inbox.try_send(apply).unwrap();
	heard.recv().unwrap();
	open.until(|open| {
		open.insides[&HELPER]
			.jobs
			.first()
			.is_some_and(|job| job.runs.len() == 1)
	});
	assert_eq!(turns.len(), 1);
}

#[test]
fn a_task_that_is_off_is_not_done() {
	let mut open = Open::with_helper();
	open.send(BotCommand::AddJob {
		bot: HELPER,
		job: job("mirar", Schedule::Every { minutes: 10 }),
	});
	open.until(|open| open.insides[&HELPER].jobs.len() == 1);
	let id = open.insides[&HELPER].jobs[0].id;
	open.send(BotCommand::ChangeJob {
		bot: HELPER,
		job: id,
		change: JobChange::On(false),
	});
	open.until(|open| !open.insides[&HELPER].jobs[0].on);
	assert_eq!(open.insides[&HELPER].jobs[0].next, None);
}

#[test]
fn a_task_calls_the_person_only_when_it_has_to() {
	let mut open = Open::with_helper();
	let measure = |amount| {
		Heard::Measured(Measure {
			amount,
			unit: "s".into(),
		})
	};
	open.mind([
		vec![text("Como siempre."), measure(1.8)],
		vec![text("Ha tardado 4 s."), measure(4.)],
	]);
	open.send(BotCommand::AddJob {
		bot: HELPER,
		job: NewJob {
			view: View::Chart,
			tells: Tells::Over(Measure {
				amount: 3.,
				unit: "s".into(),
			}),
			..job("el pago", Schedule::OnDemand)
		},
	});
	open.until(|open| open.insides[&HELPER].jobs.len() == 1);
	let run = BotCommand::RunJob {
		bot: HELPER,
		job: open.insides[&HELPER].jobs[0].id,
	};
	open.send(run.clone());
	open.until(|open| open.bot(HELPER).last == "Como siempre");
	assert_eq!(open.bot(HELPER).state, BotState::Calm);
	open.send(run);
	open.until(|open| open.bot(HELPER).state == BotState::News);
	let pieces = open.pieces(HELPER);
	let Some(Piece::Chart(chart)) = pieces.last().map(|piece| &**piece) else {
		panic!("it shows a chart");
	};
	let amounts: Vec<_> = chart
		.points
		.iter()
		.map(|point| point.value.amount)
		.collect();
	assert_eq!(amounts, [1.8, 4.]);
}

#[test]
fn a_task_that_takes_longer_than_its_time_is_not_left_waiting_again_and_again() {
	let mut open = Open::with_helper();
	open.engine.set_mind(Arc::new(NeverEnds));
	open.adds(job("mirar", Schedule::Every { minutes: 5 }));
	let now = SystemTime::now();
	let (at_it, waiting) = open.state(move |state| {
		for minute in 1..=41 {
			state.run_due(now + Duration::from_secs(60 * minute));
		}
		let waiting = state.bots.later.values().map(|later| later.len()).sum();
		(state.bots.turns.len(), waiting)
	});
	assert_eq!((at_it, waiting), (1, 0_usize));
}

#[test]
fn a_task_that_asks_another_bot_ends_with_its_answer_and_does_not_ask_for_ever() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Make {
		name: "Ojeador".into(),
		hello: "Hola".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	let asks = || {
		let (about, text) = ("El precio".into(), "¿A cuánto está?".into());
		let bot = BotId(2);
		vec![Heard::AskBot { bot, about, text }]
	};
	let both = [asks(), vec![text("A 62 €.")]];
	let turns = open.mind(both.into_iter().cycle().take(40));
	let id = open.adds(job("mirar", Schedule::OnDemand));
	open.send(BotCommand::RunJob {
		bot: HELPER,
		job: id,
	});
	open.until(|open| !open.insides[&HELPER].jobs[0].runs.is_empty());
	open.settle();
	// It asks three times, and then it has to end with what it knows.
	assert_eq!(turns.len(), 7);
	assert_eq!(open.insides[&HELPER].jobs[0].runs.len(), 1);
	assert_eq!(open.bot(BotId(2)).state, BotState::Calm);
}

#[test]
fn a_bot_goes_on_when_the_one_that_it_asked_goes_away() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Make {
		name: "Ojeador".into(),
		hello: "Hola".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	open.engine.set_mind(Arc::new(NeverEnds));
	open.send(say("Mira el precio"));
	open.settle();
	open.asks_the_other();
	assert!(open.state(|state| !state.bots.turns.contains_key(&HELPER)));
	open.send(BotCommand::Remove(BotId(2)));
	open.settle();
	let why = open.state(|state| state.bots.turns[&HELPER].why.clone());
	assert_eq!(why, Why::Answer(BotId(2)));
}

#[test]
fn what_was_chosen_among_the_answers_of_a_bot_is_told_apart_from_the_words_of_the_person() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Open(HELPER));
	let turns = open.mind([vec![
		text("¿Seguimos?"),
		Heard::Question {
			options: vec!["Sí".into(), "No, deja trazos/trazos".into()],
			power: None,
			job: None,
			bot: None,
			agent: None,
		},
	]]);
	open.send(say("Hola"));
	open.until(|open| open.bot(HELPER).state == BotState::Waiting);
	open.send(BotCommand::Answer {
		bot: HELPER,
		question: QuestionId(1),
		answer: "No, deja trazos/trazos".into(),
		job: None,
	});
	open.send(say("Otra cosa"));
	open.until(|_| turns.len() == 3);
	let chosen: Vec<bool> = std::iter::from_fn(|| turns.try_recv().ok())
		.map(|turn| turn.chosen)
		.collect();
	assert_eq!(chosen, [false, true, false]);
}

#[test]
fn bots_ask_each_other_and_the_answer_comes_back() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Make {
		name: "Ojeador".into(),
		hello: "Hola".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	let other = BotId(2);
	open.send(BotCommand::Open(HELPER));
	let turns = open.mind([
		vec![
			text("Voy a preguntar."),
			Heard::AskBot {
				bot: other,
				about: "El fallo".into(),
				text: "¿Es de la librería?".into(),
			},
		],
		vec![text("Sí, ya está arreglado.")],
		vec![text("Era de la librería.")],
	]);
	open.send(say("¿Qué pasa?"));
	open.until(|open| open.bot(HELPER).last == "Era de la librería");
	open.settle();
	let talk = &open.talks[&HELPER];
	let asked = talk.said.iter().find_map(|said| match &said.what {
		What::Bot { pieces } => pieces.iter().find_map(|piece| match &**piece {
			Piece::Asked(asked) => Some(asked.clone()),
			_ => None,
		}),
		What::Person { .. } => None,
	});
	let said = asked.unwrap().said;
	assert_eq!(said[1], (other, "Sí, ya está arreglado.".to_owned()));
	assert_eq!(open.insides[&other].friends[0].bot, HELPER);
	assert_eq!(open.bot(other).last, "Hola", "the person did not ask it");
	let whys: Vec<_> = std::iter::from_fn(|| turns.try_recv().ok())
		.map(|turn| turn.why)
		.collect();
	assert_eq!(whys, [Why::Person, Why::Bot(HELPER), Why::Answer(other)]);
}

#[test]
fn making_one_by_talking_ends_with_a_yes() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Make {
		name: "Nuevo".into(),
		hello: "¿De qué me encargo?".into(),
		face: None,
	});
	let made = BotId(2);
	let weekly = Schedule::Weekly {
		day: Day::Friday,
		at: Hour::new(17, 0),
	};
	open.mind([vec![
		Heard::AboutMe {
			name: "Cronista".into(),
			purpose: "Lo que cambia".into(),
			sentence: "Contarte cada viernes lo que ha cambiado".into(),
			never: Vec::new(),
		},
		text("¿Te gusta así?"),
		Heard::Question {
			options: vec!["Me gusta".into(), "Más corto".into()],
			power: None,
			job: Some(job(
				"resumen",
				Schedule::Weekdays {
					at: Hour::new(9, 0),
				},
			)),
			bot: None,
			agent: None,
		},
	]]);
	open.send(BotCommand::Say {
		bot: made,
		text: "Cada viernes, cuéntame lo que ha cambiado".into(),
	});
	open.until(|open| {
		open.world
			.bot(made)
			.is_some_and(|bot| bot.state == BotState::Waiting)
	});
	assert_eq!(open.bot(made).name, "Cronista");
	assert!(open.insides[&made].jobs.is_empty());
	open.send(BotCommand::Answer {
		bot: made,
		question: QuestionId(1),
		answer: "Me gusta".into(),
		job: Some(job("resumen", weekly)),
	});
	open.until(|open| open.insides[&made].jobs.len() == 1);
	assert!(!open.insides[&made].making);
	assert_eq!(open.insides[&made].jobs[0].when, weekly);
}

#[test]
fn all_of_it_is_there_the_next_day() {
	let temp = Temp::new("kept");
	let mut open = temp.open();
	open.send(helper());
	open.mind([vec![
		text("Anotado. "),
		Heard::Remember {
			text: "Sale de Madrid.".into(),
			of_person: false,
			line: None,
		},
		text("¿Algo más?"),
	]]);
	open.send(say("Salgo de Madrid"));
	open.until(|open| {
		open.world
			.bots
			.first()
			.is_some_and(|bot| bot.last == "Anotado")
	});
	open.send(BotCommand::Open(HELPER));
	open.until(|open| open.talks.contains_key(&HELPER));
	let talk = open.talks[&HELPER].clone();
	assert_eq!(talk.said.len(), 3);
	open.close();

	let mut open = temp.open();
	open.send(BotCommand::Open(HELPER));
	open.until(|open| open.talks.contains_key(&HELPER));
	assert_eq!(open.talks[&HELPER], talk);
	assert!(open.insides[&HELPER].helper);
	assert_eq!(open.memory.of(Owner::Bot(HELPER)).count(), 1);
	// A number is never given twice, or a bot would find what another one said.
	for round in 2..4 {
		open.send(BotCommand::Make {
			name: "Otro".into(),
			hello: "Hola".into(),
			face: None,
		});
		open.until(|open| open.world.bot(BotId(round)).is_some());
		open.send(BotCommand::Remove(BotId(round)));
		open.until(|open| open.world.bots.len() == 1);
	}
	open.send(BotCommand::Forget(LineId(1)));
	open.until(|open| open.memory.lines.is_empty());
	open.close();
}

/// Says a word, and another one when it is told to.
struct Halting {
	go_on: async_channel::Receiver<()>,
	went_on: async_channel::Sender<()>,
}

impl Mind for Halting {
	fn think(&self, _turn: Turn, voice: Voice) {
		let (go_on, went_on) = (self.go_on.clone(), self.went_on.clone());
		std::thread::spawn(move || {
			voice.tell(text("uno "));
			go_on.recv_blocking().unwrap();
			voice.tell(text("dos"));
			went_on.try_send(()).unwrap();
		});
	}
}

#[test]
fn only_some_think_at_once_and_the_rest_wait_their_turn() {
	/// It thinks until it is stopped.
	struct Slow;
	impl Mind for Slow {
		fn think(&self, _turn: Turn, _voice: Voice) {}
		fn stop(&self, _bot: BotId) {}
	}
	let at_once = |open: &Open, bots: u8| {
		let mut settings = crate::Settings::default();
		settings.caps.bots_at_once = bots;
		open.engine.send(Command::ChangeSettings {
			was: Arc::default(),
			to: settings,
		});
	};
	let other = BotId(2);
	let mut open = Open::with_helper();
	open.engine.set_mind(Arc::new(Slow));
	at_once(&open, 1);
	open.send(BotCommand::Make {
		name: "Nuevo".into(),
		hello: "¿De qué me encargo?".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	let works = |open: &Open, bot| open.bot(bot).state == BotState::Working;
	open.send(say("one"));
	open.send(BotCommand::Say {
		bot: other,
		text: "two".into(),
	});
	open.until(|open| open.insides[&other].queued);
	assert!(works(&open, HELPER) && !works(&open, other));
	// More room is enough for the one that waits to start.
	at_once(&open, 2);
	open.until(|open| works(open, other) && !open.insides[&other].queued);

	open.send(BotCommand::Stop(other));
	at_once(&open, 1);
	open.send(BotCommand::Say {
		bot: other,
		text: "three".into(),
	});
	open.until(|open| open.insides[&other].queued);
	open.send(BotCommand::Stop(HELPER));
	open.until(|open| works(open, other));
}

#[test]
fn a_turn_that_was_stopped_says_nothing_more() {
	let mut open = Open::with_helper();
	let (let_go_on, go_on) = async_channel::bounded(1);
	let (went_on, did_go_on) = async_channel::bounded(1);
	open.engine.set_mind(Arc::new(Halting { go_on, went_on }));
	open.send(BotCommand::Open(HELPER));
	open.send(say("Cuenta"));
	let said = |open: &Open| open.pieces(HELPER).first().map(|piece| (**piece).clone());
	let first = Some(Piece::Text("uno ".into()));
	open.until(|open| said(open) == first);
	open.send(BotCommand::Stop(HELPER));
	open.until(|open| open.bot(HELPER).state == BotState::Calm);
	let_go_on.try_send(()).unwrap();
	did_go_on.recv_blocking().unwrap();
	open.settle();
	assert_eq!(said(&open), first);
}

/// A page that is at some place, and no browser moves.
fn page() -> Arc<Page> {
	let sight = Sight {
		address: "https://shop.example/pay".into(),
		..Sight::default()
	};
	Page::still(&[], 1., Hands::Bot, sight)
}

#[test]
fn a_bot_that_needs_its_browser_goes_on_when_the_person_gives_it_back() {
	let mut open = Open::with_helper();
	let page = page();
	let shows = || Heard::Browser(Browser::new(page.clone()));
	let turns = open.mind([
		vec![shows(), text("Paga tú."), Heard::GivesBrowser],
		vec![shows(), text("Ya está pagado.")],
		vec![shows(), Heard::NeedsBrowser, text("Lo tienes tú.")],
		vec![text("Sigo.")],
	]);
	let give = |control| BotCommand::Control {
		bot: HELPER,
		control,
	};
	let browser = |open: &Open| open.insides[&HELPER].browser.clone().unwrap();
	let rests = |open: &Open| open.bot(HELPER).state != BotState::Working;
	open.send(BotCommand::Open(HELPER));
	open.send(say("Compra esto"));
	assert_eq!(turns.recv_blocking().unwrap().why, Why::Person);
	open.until(|open| open.bot(HELPER).state == BotState::Waiting);
	assert_eq!(browser(&open).control, Control::Person);
	assert_eq!(page.hands(), Hands::Person);
	assert_eq!(open.bot(HELPER).last, "Paga tú");

	open.send(give(Control::Bot));
	assert_eq!(turns.recv_blocking().unwrap().why, Why::Browser);
	open.until(|open| open.bot(HELPER).last == "Ya está pagado" && rests(open));
	assert_eq!(page.hands(), Hands::Bot);
	let left = browser(&open).left_in;
	assert_eq!(left.as_deref(), Some("https://shop.example/pay"));

	// It was not waiting for it, so there is nothing to go on with.
	open.send(give(Control::Person));
	open.send(give(Control::Bot));
	open.settle();
	assert!(turns.is_empty() && rests(&open));

	// The person took it while it was at something.
	open.send(give(Control::Person));
	open.send(say("¿Cómo va?"));
	assert_eq!(turns.recv_blocking().unwrap().why, Why::Person);
	open.until(|open| open.bot(HELPER).last == "Lo tienes tú" && rests(open));
	open.send(give(Control::Bot));
	assert_eq!(turns.recv_blocking().unwrap().why, Why::Browser);
	open.until(|open| open.bot(HELPER).last == "Sigo" && rests(open));
}

#[test]
fn a_browser_that_ends_goes_away_and_another_one_does_not() {
	let mut open = Open::with_helper();
	let (old, new) = (page(), page());
	open.mind([vec![
		Heard::Browser(Browser::new(new.clone())),
		text("Mira."),
	]]);
	open.send(say("Abre la tienda"));
	open.until(|open| open.bot(HELPER).last == "Mira");
	let forget = |open: &mut Open, page: Arc<Page>| {
		let apply = crate::engine::Message::Apply(Box::new(move |state| {
			state.forget_browser(HELPER, &page);
		}));
		open.engine.inbox.try_send(apply).unwrap();
		open.settle();
		open.insides[&HELPER].browser.is_some()
	};
	assert!(forget(&mut open, old));
	assert!(!forget(&mut open, new));
}

#[test]
fn only_the_bot_of_astreo_makes_agents() {
	let mut open = Open::with_helper();
	open.send(BotCommand::Make {
		name: "Nuevo".into(),
		hello: "¿De qué me encargo?".into(),
		face: None,
	});
	let other = BotId(2);
	let agent = crate::NewAgent {
		changes: None,
		name: "Cronista".into(),
		line: "Mira las fechas".into(),
		face: crate::Face {
			shape: crate::BotShape::Egg,
			color: 0,
		},
		instructions: "Mira las fechas.".into(),
		writes: true,
		when: crate::When::Called,
	};
	open.mind([vec![
		text("¿Lo hago?"),
		Heard::Question {
			options: vec!["Sí".into(), "No".into()],
			power: None,
			job: None,
			bot: None,
			agent: Some(agent),
		},
	]]);
	open.send(BotCommand::Say {
		bot: other,
		text: "Hazme un agente".into(),
	});
	open.until(|open| {
		let bot = open.world.bot(other);
		bot.is_some_and(|bot| bot.state == BotState::Waiting)
	});
	open.send(BotCommand::Open(other));
	open.until(|open| !open.pieces(other).is_empty());
	let pieces = open.pieces(other);
	assert!(
		matches!(&**pieces.last().unwrap(), Piece::Question(asked) if asked.agent.is_none()),
		"{pieces:?}"
	);
}
