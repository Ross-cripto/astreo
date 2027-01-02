//! The agents for one job that the bot of Astreo makes, and changes, for the person by talking.

use super::*;
use crate::{
	AgentRequest, Agents, Concern, NewAgent, Source, Specialist, SpecialistId, Title, When,
	bots::Choices,
};

const TOLD: &str = "Mira las fechas que ha tocado la tarea.\n\nNo cuentes las de las pruebas.";

fn app() -> App {
	let app = App::new();
	// Nothing here looks at the folders of who runs the tests.
	app.state(|state| {
		state.know_agents();
		state.data.agents.home = None;
		state.tell_agents();
	});
	app
}

impl App {
	fn agents(&self) -> Agents {
		self.state(|state| state.data.agents.clone())
	}

	fn mine(&self) -> Vec<Arc<Specialist>> {
		self.agents().mine
	}

	fn wants(&mut self, changes: Option<SpecialistId>) {
		self.bot(BotCommand::NewAgent {
			bot: HELPER,
			changes,
			hello: "¿Qué tiene que mirar?".into(),
		});
		self.until("what it is for", |app| {
			let first = app.pieces().first().cloned();
			first.as_deref() == Some(&Piece::NewAgent { changes })
		});
	}

	/// Says something, and it ends in a question about an agent.
	fn proposed(&mut self, text: &str) -> (Choices, NewAgent) {
		self.say(text);
		self.until("its question", |app| {
			app.world.bot(HELPER).unwrap().state == BotState::Waiting
		});
		let asked = self.asked();
		let agent = asked.agent.clone().expect("it is about an agent");
		(asked, agent)
	}
}

fn makes(more: Value) -> Value {
	let mut with = json!({
		"name": "Cronista",
		"line": "Mira que las fechas estén bien",
		"instructions": TOLD,
		"yes": "Sí",
		"no": "No",
	});
	let more = more.as_object().unwrap().clone();
	with.as_object_mut().unwrap().extend(more);
	uses("make_agent", with)
}

fn called(agent: &Specialist) -> &str {
	match &agent.title {
		Title::Own { name, .. } => name,
		Title::Included(_) => panic!("{agent:?}"),
	}
}

#[test]
fn one_is_made_only_with_a_yes_and_is_as_any_other() {
	let mut app = app();
	assert!(app.agents().helper_makes);
	let looks = || uses("agents", json!({ "step": "Miro los que hay" }));
	let ends = json!({ "comes": "after_each" });
	app.does(json!([
		[looks(), makes(json!({})), say("Este."), makes(ends.clone())],
		[say("Vale, no.")],
		[say("Otra vez."), makes(ends)],
		[looks(), say("Ya está.")],
	]));
	app.wants(None);
	app.wants(None);
	assert_eq!(app.talks[&HELPER].said.len(), 2, "it asks once");

	let (asked, agent) = app.proposed("Las fechas");
	assert!(app.prompts()[0].contains("The person wants an agent"));
	assert!(app.answers()[1].starts_with("Write first"));
	assert_eq!((&*agent.name, &*agent.instructions), ("Cronista", TOLD));
	assert_eq!((agent.writes, agent.when), (false, When::AfterEach));
	assert!(app.mine().is_empty());
	app.answer(asked.id, "No");
	app.until("its answer", |app| app.said() == "Vale, no.");
	assert!(app.mine().is_empty());

	app.proposed("Sí que lo quiero");
	// Written is the same as pressed.
	app.reads();
	app.say("sí");
	app.until("its answer", |app| app.said() == "Ya está.");
	let told = app.answers().last().unwrap().clone();
	assert!(
		told.contains("Cronista") && told.contains(TOLD) && told.contains("- Loupe: "),
		"{told}"
	);

	let app = app.reopen();
	app.state(State::know_agents);
	let mine = app.mine();
	let [agent] = &*mine else {
		panic!("{mine:?}");
	};
	assert_eq!((called(agent), &agent.source), ("Cronista", &Source::Made));
	assert_eq!(agent.manual.instructions, TOLD);
	assert!(agent.manual.only_looks());
	assert_eq!(agent.when(), When::AfterEach);

	let remove = AgentRequest::Remove(agent.id);
	app.engine.send(Command::Agents(remove));
	assert!(app.mine().is_empty());
	let app = app.reopen();
	app.state(State::know_agents);
	assert!(app.mine().is_empty());
}

#[test]
fn what_it_writes_of_one_is_held() {
	let mut app = app();
	app.engine
		.send(Command::Agents(AgentRequest::Add("reviewer".into())));
	let tries = [
		(json!({ "name": "x".repeat(25) }), "Its `name` has 25"),
		(json!({ "line": "x".repeat(81) }), "Its `line` has 81"),
		(
			json!({ "instructions": "x".repeat(3001) }),
			"Its `instructions` has 3001",
		),
		(json!({ "instructions": "\u{200b} \n" }), "Write its `inst"),
		// What comes with Astreo, in any language and not only what is in use, and who else is here.
		(json!({ "name": "lupa" }), "There is already one called"),
		(json!({ "name": "Loupe" }), "There is already one called"),
		(json!({ "name": "AYUDANTE" }), "There is already one called"),
		(json!({ "name": "Codex" }), "There is already one called"),
		(
			json!({ "writes": true, "comes": "access" }),
			"One that changes files comes only",
		),
		(json!({ "changes": 1 }), "You did not make an agent 1"),
		(json!({ "changes": 9 }), "You did not make an agent 9"),
		// It has no word for more than that.
		(json!({ "tools": ["Bash"] }), ""),
		(json!({ "model": "opus" }), ""),
		(json!({ "yes": "No" }), "`yes` and `no` are plain"),
	];
	let mut turn = vec![say("Este.")];
	turn.extend(tries.iter().map(|(with, _)| makes(with.clone())));
	turn.push(makes(json!({
		"name": " Cro\u{202e}nista ",
		"instructions": "Uno\n\n\n\n\n\nDos",
		"writes": true,
		"face": { "shape": "cloud", "color": "sky" },
	})));
	app.does(json!([turn, [say("Vale.")]]));
	let (asked, agent) = app.proposed("Uno de fechas");
	let answers = app.answers();
	for ((with, why), answer) in tries.iter().zip(&answers) {
		assert!(answer.starts_with(why), "{with}: {answer}");
		assert!(!answer.starts_with("Done"), "{with}: {answer}");
	}
	assert_eq!(
		(&*agent.name, &*agent.instructions),
		("Cronista", "Uno\n\nDos")
	);
	assert_eq!((agent.writes, agent.when), (true, When::Called));
	assert_eq!(agent.face.color, 0x38a3ea);

	// A yes that could mean something else is none.
	app.answer(asked.id, "Me gusta");
	app.until("its answer", |app| app.said() == "Vale.");
	assert_eq!(app.mine().len(), 1);
}

#[test]
fn one_that_it_made_is_changed_by_talking() {
	let mut app = app();
	let more = json!({
		"changes": 1, "name": "Fechas", "instructions": "Mira también las horas.", "comes": "data",
	});
	app.does(json!([
		[say("Este."), makes(json!({}))],
		[say("Hecho.")],
		[say("Otro igual."), makes(json!({})), makes(more.clone())],
		[say("Cambiado.")],
		[say("Y otra vez."), makes(more)],
		[say("Listo.")],
	]));
	let (asked, before) = app.proposed("Uno de fechas");
	app.answer(asked.id, "Sí");
	app.until("its answer", |app| app.said() == "Hecho.");
	let id = app.mine()[0].id;

	app.wants(Some(id));
	let (asked, agent) = app.proposed("Que mire las horas");
	assert!(app.prompts()[2].contains("something changed in the agent 1"));
	// Another with its name is not the same one.
	assert!(app.answers()[1].starts_with("There is already one called"));
	assert_eq!(
		(agent.changes, agent.face),
		(Some(id), before.face),
		"it is still who it was"
	);
	assert_eq!(called(&app.mine()[0]), "Cronista");
	app.answer(asked.id, "Sí");
	app.until("its answer", |app| app.said() == "Cambiado.");
	let mine = app.mine();
	assert_eq!((mine.len(), mine[0].id), (1, id));
	assert_eq!(called(&mine[0]), "Fechas");
	assert_eq!(mine[0].manual.instructions, "Mira también las horas.");
	assert_eq!(mine[0].when(), When::Touches(Concern::Data));

	// It was taken away while the person read how it would be: they said yes to that.
	let (asked, _) = app.proposed("Otra vez");
	app.engine.send(Command::Agents(AgentRequest::Remove(id)));
	app.answer(asked.id, "Sí");
	app.until("its answer", |app| app.said() == "Listo.");
	assert_eq!(called(&app.mine()[0]), "Fechas");
}

#[test]
fn there_is_who_makes_them_only_while_something_can_think() {
	let app = app();
	let known = |app: &App, known: [WriterState; 2]| {
		app.state(move |state| {
			let list = [Agent::Claude, Agent::Codex].into_iter().zip(known);
			state.writers.list = list
				.map(|(agent, state)| Writer {
					agent,
					state,
					has_specialists: false,
				})
				.collect();
			state.see_who_makes_agents();
			state.data.agents.helper_makes
		})
	};
	let out = WriterState::SignedOut { tried: false };
	assert!(!known(&app, [WriterState::Missing, out.clone()]));
	assert!(known(&app, [WriterState::Ready { plan: None }, out]));
}

#[test]
fn what_was_asked_before_there_were_agents_still_reads() {
	let old = json!({ "id": 1, "options": ["Sí"], "power": null, "job": null, "answer": null });
	let old: Choices = serde_json::from_value(old).unwrap();
	assert_eq!(old.agent, None);
}
