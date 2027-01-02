//! What was being done, or waited, when Astreo was closed, and what could not be read when it opened.

use rusqlite::Connection;

use super::*;
use crate::Failure;

impl Temp {
	/// What only happens when something went wrong with what is kept.
	fn damage(&self, how: &str) {
		let db = Connection::open(self.0.join("astreo.db")).unwrap();
		db.execute_batch(how).unwrap();
	}

	fn kept(&self, what: &str) -> Vec<String> {
		let db = Connection::open(self.0.join("astreo.db")).unwrap();
		let mut query = db.prepare(what).unwrap();
		let rows = query.query_map([], |row| row.get(0)).unwrap();
		rows.map(Result::unwrap).collect()
	}

	/// Opened with a bot that is there from before, and somebody to think for it.
	fn open_again(&self, lines: impl IntoIterator<Item = Vec<Heard>>) -> (Open, Receiver<Turn>) {
		let mut open = self.open();
		open.until(|open| open.insides.contains_key(&HELPER));
		open.send(BotCommand::Open(HELPER));
		let turns = open.mind(lines);
		open.settle();
		(open, turns)
	}
}

impl Open {
	fn troubles(&self, bot: BotId) -> Vec<Snag> {
		let said = self.talks.get(&bot).map(|talk| talk.said.clone());
		let said = said.unwrap_or_default();
		said.iter().filter_map(|it| it.trouble().cloned()).collect()
	}

	/// The next thing that it says that went wrong.
	fn fails(&mut self) -> Failure {
		loop {
			let update = self.updates.recv_blocking().unwrap();
			if let Update::Failed(failure) = update {
				return failure;
			}
		}
	}
}

fn whys(turns: &Receiver<Turn>) -> Vec<(Why, String)> {
	std::iter::from_fn(|| turns.try_recv().ok())
		.map(|turn| (turn.why, turn.text.as_text().unwrap().to_owned()))
		.collect()
}

#[test]
fn a_task_that_was_cut_is_told_and_done_again_when_the_person_wants() {
	let temp = Temp::new("cut");
	let mut open = temp.open();
	open.send(helper());
	open.engine.set_mind(Arc::new(NeverEnds));
	let weekly = Schedule::Weekly {
		day: Day::Monday,
		at: Hour::new(3, 0),
	};
	let id = open.adds(job("repaso", weekly));
	open.state(|state| {
		let at = state.data.bots.insides[&HELPER].jobs[0].next.unwrap();
		state.run_due(at);
		assert!(state.bots.turns.contains_key(&HELPER));
	});
	open.close();

	let (open, turns) = temp.open_again([vec![text("Todo bien.")]]);
	assert!(turns.is_empty(), "it could have been half done");
	assert_eq!(open.troubles(HELPER), [Snag::Cut]);
	let last = open.talks[&HELPER].said.len() - 1;
	assert_eq!(open.talks[&HELPER].stopped_at(), Some(last));
	assert_eq!(open.bot(HELPER).state, BotState::Calm);
	open.close();

	// It can still be done again after another close.
	let (mut again, turns) = temp.open_again([vec![text("Todo bien.")]]);
	assert_eq!(again.troubles(HELPER), [Snag::Cut]);
	again.send(BotCommand::Retry(HELPER));
	again.until(|open| open.insides[&HELPER].jobs[0].runs.len() == 1);
	again.settle();
	assert_eq!(whys(&turns), [(Why::Job(id), "do repaso".to_owned())]);
	assert_eq!(again.troubles(HELPER), []);
	again.close();

	let (again, turns) = temp.open_again([]);
	assert!(turns.is_empty());
	assert_eq!(again.troubles(HELPER), []);
}

#[test]
fn what_waited_is_done_by_itself_only_when_it_is_a_task() {
	let temp = Temp::new("waited");
	let mut open = temp.open();
	open.send(helper());
	open.engine.set_mind(Arc::new(NeverEnds));
	let id = open.adds(job("mirar", Schedule::OnDemand));
	open.send(say("Busca un vuelo"));
	open.send(BotCommand::RunJob {
		bot: HELPER,
		job: id,
	});
	open.settle();
	open.close();

	let (mut open, turns) = temp.open_again([vec![text("Visto.")], vec![text("Hay uno.")]]);
	open.until(|open| open.insides[&HELPER].jobs[0].runs.len() == 1);
	open.settle();
	assert_eq!(whys(&turns), [(Why::Job(id), "do mirar".to_owned())]);
	// What the person asked is over what came of the task, and has how to do it again.
	assert_eq!(open.troubles(HELPER), [Snag::Cut]);
	assert!(open.talks[&HELPER].stopped_at().is_some());
	open.send(BotCommand::Retry(HELPER));
	open.until(|open| open.bot(HELPER).last == "Hay uno");
	open.settle();
	assert_eq!(whys(&turns), [(Why::Person, "Busca un vuelo".to_owned())]);
	assert_eq!(open.troubles(HELPER), []);
}

#[test]
fn what_one_did_for_another_is_told_by_the_one_that_the_person_asked() {
	let temp = Temp::new("between");
	let mut open = temp.open();
	open.send(helper());
	open.send(BotCommand::Make {
		name: "Ojeador".into(),
		hello: "Hola".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	let other = BotId(2);
	open.engine.set_mind(Arc::new(NeverEnds));
	open.send(say("¿A cuánto está?"));
	open.settle();
	open.asks_the_other();
	open.close();

	let (mut open, turns) = temp.open_again([vec![text("A 62 €.")]]);
	assert!(turns.is_empty());
	assert_eq!(open.troubles(HELPER), [Snag::Cut]);
	assert_eq!(open.bot(other).state, BotState::Calm);
	open.send(BotCommand::Retry(HELPER));
	open.until(|open| open.bot(HELPER).last == "A 62 €");
	assert_eq!(whys(&turns), [(Why::Person, "¿A cuánto está?".to_owned())]);
}

#[test]
fn what_could_not_be_read_is_never_written_over() {
	let temp = Temp::new("unread");
	let mut open = temp.open();
	open.send(helper());
	open.send(BotCommand::Make {
		name: "Ojeador".into(),
		hello: "Hola".into(),
		face: None,
	});
	open.until(|open| open.world.bots.len() == 2);
	open.mind([vec![
		Heard::Remember {
			text: "Vive en Lugo".into(),
			of_person: true,
			line: None,
		},
		text("Vale."),
	]]);
	open.send(say("Vivo en Lugo"));
	open.until(|open| open.bot(HELPER).last == "Vale");
	open.settle();
	open.close();
	let all = [
		"SELECT content FROM memory",
		"SELECT quote(content) FROM bot_insides WHERE bot = 1",
		"SELECT count(*) || '' FROM bot_talk",
	];
	// The first row, so that the other one is what comes after it.
	let row = temp
		.kept("SELECT content FROM bot_insides WHERE bot = 1")
		.remove(0);
	temp.damage("UPDATE bot_insides SET content = X'00' WHERE bot = 1");
	let before = all.map(|what| temp.kept(what));
	assert!(before[0][0].contains("Lugo"));

	let mut open = temp.open();
	open.fails();
	// The window asks for it each time it opens, and the one that there is has not been read.
	open.send(helper());
	open.send(BotCommand::Open(BotId(2)));
	open.send(BotCommand::AddJob {
		bot: BotId(2),
		job: job("mirar", Schedule::OnDemand),
	});
	open.settle();
	assert_eq!(open.state(|state| state.data.world.bots.len()), 2);
	open.close();
	assert_eq!(all.map(|what| temp.kept(what)), before);

	temp.damage(&format!(
		"UPDATE bot_insides SET content = '{}' WHERE bot = 1",
		row.replace('\'', "''")
	));
	let (open, _) = temp.open_again([]);
	assert!(open.insides[&HELPER].helper);
}

#[test]
fn a_line_of_a_conversation_that_cannot_be_read_hides_no_other_and_stays() {
	let temp = Temp::new("line");
	let mut open = temp.open();
	open.send(helper());
	open.until(|open| open.world.bots.len() == 1);
	open.mind([vec![text("Vale.")]]);
	open.send(say("Hola"));
	open.until(|open| open.bot(HELPER).last == "Vale");
	open.settle();
	open.close();
	let rows = "SELECT position || ' ' || quote(content) FROM bot_talk ORDER BY position";
	let before = temp.kept(rows);
	assert_eq!(before.len(), 3);
	// The first and the last, so that what comes after goes over neither.
	temp.damage("UPDATE bot_talk SET content = X'00' WHERE position = 0");
	temp.damage("UPDATE bot_talk SET content = 'half' WHERE position = 2");
	let damaged = temp.kept(rows);

	let mut open = temp.open();
	open.send(BotCommand::Open(HELPER));
	open.fails();
	open.until(|open| open.talks.contains_key(&HELPER));
	assert_eq!(open.talks[&HELPER].said.len(), 1);
	open.mind([vec![text("Hecho.")]]);
	open.send(say("Otra cosa"));
	open.until(|open| {
		let bot = open.world.bot(HELPER);
		bot.is_some_and(|bot| bot.last == "Hecho")
	});
	open.settle();
	open.close();

	let after = temp.kept(rows);
	assert_eq!(after[..3], damaged);
	assert_eq!(after.len(), 5);
	assert!(after[3].starts_with("3 ") && after[3].contains("Otra cosa"));
	assert!(after[4].starts_with("4 ") && after[4].contains("Hecho"));
}

#[test]
fn a_conversation_of_a_harness_that_cannot_be_read_hides_no_other_and_stays() {
	let temp = Temp::new("harness");
	let mut open = temp.open();
	open.send(helper());
	open.engine.set_mind(Arc::new(NeverEnds));
	for name in ["one", "two"] {
		let path = temp.0.join(name);
		std::fs::create_dir(&path).unwrap();
		open.engine.send(Command::AddProject { path });
	}
	open.until(|open| open.world.projects.len() == 2);
	let says = |open: &Open, project, text: &str| {
		open.engine.send(Command::SayOfHarness {
			project: ProjectId(project),
			text: text.into(),
		});
	};
	says(&open, 1, "Nada de publicar");
	says(&open, 2, "Con pruebas");
	open.settle();
	open.close();
	let kept = "SELECT content FROM harness_talk ORDER BY project";
	assert_eq!(temp.kept(kept).len(), 2);
	temp.damage("UPDATE harness_talk SET content = X'00' WHERE project = 1");

	let mut open = temp.open();
	open.fails();
	let there = open.state(|state| {
		let talks = state.data.harness_talks.keys().map(|project| project.0);
		talks.collect::<Vec<_>>()
	});
	assert_eq!(there, [2]);
	says(&open, 1, "Y otra cosa");
	says(&open, 2, "Y otra cosa");
	open.settle();
	open.close();
	let blobs = "SELECT typeof(content) FROM harness_talk ORDER BY project";
	assert_eq!(temp.kept(blobs), ["blob", "text"]);
	let kept = temp.kept("SELECT content FROM harness_talk WHERE project = 2");
	assert!(kept[0].contains("Y otra cosa"), "{}", kept[0]);
}

#[test]
fn a_conversation_of_a_harness_that_could_not_be_written_is_written_later() {
	let temp = Temp::new("later");
	let mut open = temp.open();
	let path = temp.0.join("one");
	std::fs::create_dir(&path).unwrap();
	open.engine.send(Command::AddProject { path });
	open.until(|open| open.world.projects.len() == 1);
	temp.damage("ALTER TABLE harness_talk RENAME TO away");
	open.engine.send(Command::SayOfHarness {
		project: ProjectId(1),
		text: "Nada de publicar".into(),
	});
	open.fails();
	temp.damage("ALTER TABLE away RENAME TO harness_talk");
	open.settle();
	open.close();
	let kept = temp.kept("SELECT content FROM harness_talk");
	assert!(kept[0].contains("Nada de publicar"));
}
