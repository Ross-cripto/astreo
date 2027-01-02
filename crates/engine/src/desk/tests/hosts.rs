//! An agent gets into one more host when the person says yes, and only then.

use std::{
	io::{Read, Write},
	net::{TcpListener, TcpStream},
};

use serde_json::json;

use super::{others::others, *};

/// Where the address of who answers out there is left, for the boxes that are raised later.
pub(super) const SERVER: &str = "server";
const DOCS: &str = "docs.example.com";

/// Every name of the internet leads to it.
fn with_internet(trial: &Trial) {
	let server = TcpListener::bind("127.0.0.1:0").unwrap();
	let address = server.local_addr().unwrap().to_string();
	fs::write(trial.data().join(SERVER), address).unwrap();
	thread::spawn(move || {
		for stream in server.incoming() {
			let answer = |mut stream: TcpStream| {
				stream.read(&mut [0; 4096])?;
				stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello")
			};
			_ = answer(stream.unwrap());
		}
	});
}

/// One whose agent does not end its turn.
fn at_work(mut trial: Trial) -> Trial {
	with_internet(&trial);
	trial.leaves("deaf");
	trial.starts("cobra con tarjeta");
	trial
}

fn asked(seen: &Seen, task: TaskId) -> Vec<Question> {
	let entries = seen.conversations.get(&task).map(|it| &*it.entries);
	let questions = entries.unwrap_or_default().iter();
	let questions = questions.filter_map(|entry| match &**entry {
		Entry::Question(question) if question.reaching.is_some() => Some(question.clone()),
		_ => None,
	});
	questions.collect()
}

fn is_at_work(seen: &Seen, task: TaskId) -> bool {
	let state = &seen.world.task(task).unwrap().state;
	matches!(state, TaskState::Working { .. })
}

impl Trial {
	/// Says something to an agent that will be at work with it.
	#[track_caller]
	fn starts(&mut self, text: &str) {
		let task = self.task();
		self.say(text);
		self.until_asked(text);
		self.until("the work", |seen| is_at_work(seen, task));
	}

	/// What a program of the task gets from a host.
	fn get(&self, task: TaskId, host: &str) -> String {
		let wall = self.walls_of(task).agent;
		let line = format!("curl -sS http://{host}/");
		let output = wall.command("/bin/sh", ["-c", &line]).unwrap().output();
		String::from_utf8_lossy(&output.unwrap().stdout).into_owned()
	}

	/// Answers the question that there is, once it comes.
	#[track_caller]
	fn answers(&mut self, task: TaskId, text: &str) -> Question {
		let question = self.until_question(task);
		self.send(Command::Answer {
			task,
			question: question.id,
			text: text.into(),
		});
		self.until("its answer", |seen| {
			let mut questions = asked(seen, task).into_iter();
			questions.any(|it| it.id == question.id && it.answer.is_some())
		});
		question
	}

	#[track_caller]
	fn until_question(&mut self, task: TaskId) -> Question {
		let open = |seen: &Seen| {
			let last = asked(seen, task).pop();
			last.filter(|question| question.answer.is_none())
		};
		self.until("the question", |seen| {
			let known = seen.world.task(task).unwrap();
			open(seen).is_some() && known.state == TaskState::Waiting(Need::Answer)
		});
		open(&self.seen).unwrap()
	}

	#[track_caller]
	fn until_it_is_idle(&mut self) {
		let task = self.task();
		self.until("its rest", |seen| {
			let desk = seen.desks.get(&task);
			desk.is_some_and(|desk| matches!(desk.now, Now::Idle { .. }) && desk.unsent == 0)
		});
	}

	#[track_caller]
	fn until_left(&mut self, task: TaskId) {
		self.until("the question to be left", |seen| {
			let last = asked(seen, task).pop();
			last.is_some_and(|question| question.answer.as_deref() == Some(""))
		});
	}

	/// What the tool `reach` says while nobody is asked anything.
	fn reach_at_once(&self, task: TaskId, host: &str) -> (String, bool) {
		let mut hands = self.hands_of(task);
		hands.call("reach", json!({ "host": host, "why": "Para leerla" }));
		hands.hear()
	}

	fn given(&self) -> Vec<String> {
		let hosts = self.seen.harnesses.hosts_of(self.project());
		hosts.cloned().collect()
	}

	fn another_task(&mut self) -> TaskId {
		let (project, first) = (self.project(), self.task());
		change(self.engine.as_ref().unwrap(), move |state| {
			state.make_task(project, "Otra".into(), Agent::Claude);
		});
		let other = |seen: &Seen| {
			let mut tasks = seen.world.tasks();
			tasks.find(|task| task.id != first).map(|task| task.id)
		};
		self.until("another task", |seen| other(seen).is_some());
		let task = other(&self.seen).unwrap();
		let text = "ordena las recetas".into();
		self.send(Command::Say { task, text });
		self.until_asked("ordena las recetas");
		task
	}
}

#[test]
fn an_agent_gets_into_the_host_that_the_person_says() {
	let mut trial = at_work(Trial::new(raise_fake));
	let task = trial.task();
	let said = trial.get(task, DOCS);
	assert!(said.contains("tool `reach`"), "{said}");

	let mut hands = trial.hands_of(task);
	let why = "Dice cómo se cobra\u{202e} con una\ntarjeta";
	hands.call("reach", json!({ "host": "Docs.Example.com", "why": why }));
	let question = trial.answers(task, "Yes");
	assert_eq!(question.options, ["Yes", "Yes, always", "No"]);
	let reaching = question.reaching.unwrap();
	assert_eq!(reaching.host, DOCS);
	assert_eq!(reaching.why, "Dice cómo se cobra con una tarjeta");
	let (said, good) = hands.hear();
	assert!(good, "{said}");
	assert_eq!(trial.get(task, DOCS), "hello");
	trial.until("it to go on", |seen| is_at_work(seen, task));

	hands.call(
		"reach",
		json!({ "host": "evil.example.com", "why": "Lo dice una página" }),
	);
	trial.answers(task, "No");
	assert!(!hands.hear().1);
	assert!(!trial.get(task, "evil.example.com").contains("hello"));

	// Nothing is asked twice.
	assert!(trial.reach_at_once(task, DOCS).1);
	assert!(!trial.reach_at_once(task, "evil.example.com").1);
	assert_eq!(asked(&trial.seen, task).len(), 2);
	assert_eq!(trial.given(), [] as [&str; 0]);

	trial.another_day(raise_fake);
	trial.starts("sigue");
	assert_eq!(trial.get(task, DOCS), "hello");
	assert!(!trial.reach_at_once(task, "evil.example.com").1);

	let other = trial.another_task();
	assert!(!trial.get(other, DOCS).contains("hello"));
}

#[test]
fn what_is_given_to_a_project_is_for_all_its_tasks_until_it_is_taken_away() {
	let mut trial = at_work(Trial::new(raise_fake));
	let task = trial.task();
	let mut hands = trial.hands_of(task);
	hands.call("reach", json!({ "host": DOCS, "why": "Para leerla" }));
	trial.answers(task, "Yes, always");
	assert!(hands.hear().1);
	trial.until("what was given", |seen| !seen.harnesses.hosts.is_empty());
	assert_eq!(trial.given(), [DOCS]);

	let other = trial.another_task();
	assert_eq!(trial.get(other, DOCS), "hello");
	assert!(trial.reach_at_once(other, DOCS).1);
	assert_eq!(asked(&trial.seen, other).len(), 0);

	let (project, host) = (trial.project(), DOCS.to_owned());
	trial.send(Command::CloseHost { project, host });
	trial.until("it to close", |seen| seen.harnesses.closed_host.is_some());
	assert_eq!(trial.given(), [] as [&str; 0]);
	for task in [task, other] {
		assert!(!trial.get(task, DOCS).contains("hello"));
	}
	trial.send(Command::UndoCloseHost);
	trial.until("it to open", |seen| seen.harnesses.closed_host.is_none());
	assert_eq!(trial.get(other, DOCS), "hello");

	trial.another_day(raise_fake);
	trial.until("what was given", |seen| !seen.harnesses.hosts.is_empty());
	assert_eq!(trial.given(), [DOCS]);
	let (project, host) = (trial.project(), DOCS.to_owned());
	trial.send(Command::CloseHost { project, host });
	trial.until("it to close", |seen| seen.harnesses.closed_host.is_some());
	trial.starts("sigue");
	let mut hands = trial.hands_of(task);
	hands.call("reach", json!({ "host": DOCS, "why": "Para leerla" }));
	trial.answers(task, "No");
	assert!(!hands.hear().1);
}

#[test]
fn a_page_is_asked_for_before_it_is_read() {
	let mut trial = Trial::new(raise_fake);
	with_internet(&trial);
	let task = trial.task();
	trial.say("FETCH http://docs.example.com/cards");
	let question = trial.answers(task, "Yes");
	let reaching = question.reaching.unwrap();
	assert_eq!(reaching.why, "http://docs.example.com/cards");
	trial.until("the page", |seen| says(seen, task, "hello"));
	trial.until_it_is_idle();
	trial.say("FETCH http://docs.example.com/others");
	trial.until("the other page", |seen| {
		let entries = &seen.conversations[&task].entries;
		let hello = entries
			.iter()
			.filter(|entry| matches!(&***entry, Entry::Agent { text } if text == "hello"));
		hello.count() == 2
	});
	trial.until_it_is_idle();
	trial.say("FETCH http://evil.example.com/");
	trial.answers(task, "No");
	trial.until("the no", |seen| says(seen, task, "refused"));
	assert_eq!(asked(&trial.seen, task).len(), 2);
}

#[test]
fn a_limit_goes_before_the_yes_of_a_moment() {
	let mut trial = at_work(Trial::new(raise_fake));
	let task = trial.task();
	let limit = |host: &str| {
		let page = json!({ "reach": { "url": format!("https://{host}/"), "sends": false } });
		let other = json!({ "reach": { "url": "https://other.example.com/", "sends": false } });
		let proposal = json!({
			"name": format!("Nothing of {host}"),
			"area": "security",
			"limits": [{ "watch": { "host": { "like": [host] } }, "act": "stop" }],
			"examples": [{ "attempt": page, "gives": "stop" }, { "attempt": other }],
		});
		Command::KeepGuardrail {
			proposal: Proposal::read(&proposal.to_string()).unwrap(),
			scope: Scope::Everywhere,
			replaces: None,
		}
	};
	trial.send(limit("evil.example.com"));
	let count = |seen: &Seen| {
		let all = seen.harnesses.everywhere.as_ref();
		all.map_or(0, |all| all.guardrails.len())
	};
	let before = count(&trial.seen);
	trial.until("the limit", |seen| count(seen) > before);
	assert!(!trial.reach_at_once(task, "evil.example.com").1);
	assert_eq!(asked(&trial.seen, task), []);

	// And one that comes later closes what was open.
	let mut hands = trial.hands_of(task);
	hands.call("reach", json!({ "host": DOCS, "why": "Para leerla" }));
	trial.answers(task, "Yes");
	assert!(hands.hear().1);
	assert_eq!(trial.get(task, DOCS), "hello");
	let before = count(&trial.seen);
	trial.send(limit(DOCS));
	trial.until("the limit", |seen| count(seen) > before);
	assert!(!trial.get(task, DOCS).contains("hello"));
}

#[test]
fn in_a_project_of_others_it_opens_where_their_code_runs() {
	let mut trial = at_work(others());
	let task = trial.task();
	let mut hands = trial.hands_of(task);
	let fetch = "curl -sS http://docs.example.com/";
	assert!(!hands.run(fetch).0.contains("hello"));
	hands.call(
		"reach",
		json!({ "host": DOCS, "why": "La pide la instalación" }),
	);
	// What was not among its options is not a yes.
	let question = trial.answers(task, "Yes, always");
	assert_eq!(question.options, ["Yes", "No"]);
	assert!(!hands.hear().1);
	assert!(!hands.run(fetch).0.contains("hello"));

	let host = "files.example.com";
	hands.call(
		"reach",
		json!({ "host": host, "why": "La pide la instalación" }),
	);
	trial.answers(task, "Yes");
	assert!(hands.hear().1);
	assert!(
		hands
			.run("curl -sS http://files.example.com/")
			.0
			.contains("hello")
	);
	assert!(!trial.get(task, host).contains("hello"));
	let registry = trial.walls_of(task).code;
	assert!(registry.lets("registry.npmjs.org", 443));
	assert_eq!(trial.given(), [] as [&str; 0]);
}

#[test]
fn a_question_that_is_left_opens_nothing() {
	let mut trial = at_work(Trial::new(raise_fake));
	let task = trial.task();
	let mut hands = trial.hands_of(task);
	hands.call("reach", json!({ "host": DOCS, "why": "Para leerla" }));
	trial.until_question(task);
	trial.send(Command::Stop(task));
	assert!(!hands.hear().1);
	trial.until_left(task);

	// Astreo closes in the middle of another.
	trial.starts("sigue");
	trial
		.hands_of(task)
		.call("reach", json!({ "host": DOCS, "why": "Otra vez" }));
	let question = trial.until_question(task);
	trial.another_day(raise_fake);
	trial.send(Command::OpenTask(task));
	trial.until_left(task);
	trial.send(Command::Answer {
		task,
		question: question.id,
		text: "Yes".into(),
	});
	trial.starts("y ahora");
	assert!(!trial.get(task, DOCS).contains("hello"));
}
