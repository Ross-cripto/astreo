//! An agent that asks for one more host, with its tool or by going to read a page.

use std::{
	io::{BufRead, BufReader},
	os::unix::net::UnixStream,
	sync::Mutex,
};

use super::*;
use crate::{
	Reaching,
	sandbox::HostRule,
	tools::{Call, Server, Tool},
};

/// It works until the test lets it end its turn.
pub(super) fn play_waiting(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	fake.says("m1", "I look for it");
	while !fake.log.with_file_name("over").exists() {
		thread::sleep(Duration::from_millis(5));
	}
	fake.end(&prompt);
}

pub(super) fn play_page(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
	fake.ask("session/request_permission", json!({
		"sessionId": "s1",
		"toolCall": {
			"toolCallId": "c1", "title": "Fetch", "kind": "fetch", "status": "pending",
			"rawInput": { "url": PAGE },
		},
		"options": [option("yes", "allow_once"), option("always", "allow_always"), option("no", "reject_once")],
	}));
	let answer = fake.wait("");
	fake.says("m1", &answer["result"]["outcome"].to_string());
	fake.end(&prompt);
}

const PAGE: &str = "https://docs.example.com/cards?of=test";

/// Who would open them.
#[derive(Default)]
struct Doors {
	refuses: bool,
	said: Mutex<Vec<(String, Choice)>>,
}

impl Hosts for Doors {
	fn look(&self, _: &HostRule) -> Known {
		Known::Ask {
			always: true,
			limit: None,
		}
	}

	fn decide(&self, host: &HostRule, choice: Choice) -> Result<(), String> {
		self.said.lock().unwrap().push((host.to_string(), choice));
		let yes = matches!(choice, Choice::Yes | Choice::YesAlways) && !self.refuses;
		yes.then_some(()).ok_or_else(|| "it stays closed".into())
	}
}

struct Asks {
	trial: Trial,
	doors: Arc<Doors>,
	calls: Receiver<Call>,
	line: BufReader<UnixStream>,
	_server: Server,
}

impl Asks {
	fn new(script: &str, doors: Doors, limits: Limits) -> Self {
		let doors = Arc::new(doors);
		let known = doors.clone();
		let trial = open_with(
			script,
			|start| {
				start.hosts = Some(known);
				start.judge = Some(Judge::new(|action, _| match action {
					Action::Try(Attempt::Reach { url, .. }) => Ruling::Reach {
						host: HostRule::asked(url).unwrap(),
						address: url.clone(),
						always: false,
						limit: None,
					},
					_ => Ruling::Go,
				}));
			},
			limits,
		);
		let (give, calls) = channel();
		let tool = Tool::new("reach", "", json!({ "type": "object" }));
		let server = Server::open(trial.folder.path(), vec![tool], move |call| {
			_ = give.send(call);
		});
		let server = server.unwrap();
		let line = UnixStream::connect(&server.door().arguments[1]).unwrap();
		line.set_read_timeout(Some(PATIENCE)).unwrap();
		trial.say("Look at the cards");
		Self {
			trial,
			doors,
			calls,
			line: BufReader::new(line),
			_server: server,
		}
	}

	fn at_work(script: &str) -> Self {
		let asks = Self::new(script, Doors::default(), limits());
		asks.trial
			.until(|live| entries(live).contains(&agent("I look for it")));
		asks
	}

	fn reach(&mut self, id: u64, host: &str, why: &str) {
		let params = json!({ "name": "reach", "arguments": {} });
		let call = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params });
		writeln!(self.line.get_mut(), "{call}").unwrap();
		self.trial.session.reach(Wish {
			host: HostRule::asked(host).unwrap(),
			why: why.into(),
			answer: self.calls.recv_timeout(PATIENCE).unwrap().answer,
		});
	}

	/// What the tool answers, and whether it is a yes.
	fn hear(&mut self) -> (String, bool) {
		let mut line = String::new();
		self.line.read_line(&mut line).unwrap();
		let answer: Value = serde_json::from_str(&line).unwrap();
		let result = &answer["result"];
		let text = result["content"][0]["text"].as_str().unwrap();
		(text.to_owned(), result["isError"] == false)
	}

	#[track_caller]
	fn asked(&self) -> Ask {
		self.trial.until(|live| live.ask.is_some()).ask.unwrap()
	}

	fn answer(&self, ask: &Ask, text: &str) {
		self.trial.session.answer(ask.question, vec![text.into()]);
	}

	fn said(&self) -> Vec<(String, Choice)> {
		self.doors.said.lock().unwrap().clone()
	}
}

fn questions(live: &Live) -> Vec<Question> {
	let questions = entries(live).into_iter().filter_map(|entry| match entry {
		Entry::Question(question) => Some(question),
		_ => None,
	});
	questions.collect()
}

#[test]
fn several_calls_for_a_host_are_one_question() {
	let mut asks = Asks::at_work("waits");
	asks.reach(1, "docs.example.com", "How a card is charged");
	asks.reach(2, "https://docs.example.com/other", "Another reason");
	let live = asks.trial.until(|live| live.ask.is_some());
	assert_eq!(live.now, Now::Asking);
	let ask = live.ask.clone().unwrap();
	assert_eq!(
		ask.kind,
		AskKind::Permission {
			wants: Doing::Browsing {
				what: "docs.example.com".into()
			},
			choices: vec![Choice::Yes, Choice::YesAlways, Choice::No],
		}
	);
	let [question] = &questions(&live)[..] else {
		panic!("{live:#?}");
	};
	assert_eq!(question.options, ["Yes", "Yes, always", "No"]);
	let reaching = Reaching {
		host: "docs.example.com".into(),
		why: "How a card is charged".into(),
	};
	assert_eq!(question.reaching, Some(reaching));

	asks.answer(&ask, "Yes, always");
	assert!(asks.hear().1 && asks.hear().1);
	let live = asks.trial.until(|live| live.ask.is_none());
	assert_eq!(questions(&live).len(), 1);
	assert_eq!(
		asks.said(),
		[("docs.example.com".into(), Choice::YesAlways)]
	);
}

#[test]
fn only_one_of_its_options_is_a_yes() {
	let mut asks = Asks::at_work("waits");
	for (id, said) in [(1, "No"), (2, "yes"), (3, "Yes to the other one")] {
		asks.reach(id, "docs.example.com", "To read it");
		let ask = asks.asked();
		asks.answer(&ask, said);
		assert_eq!(asks.hear(), ("it stays closed".into(), false), "{said}");
		asks.trial.until(|live| live.ask.is_none());
	}
	asks.reach(4, "docs.example.com", "To read it");
	let ask = asks.asked();
	asks.answer(&ask, " ");
	assert!(asks.hear().0.contains("no answer"));
	let choices = asks.said().into_iter().map(|(_, choice)| choice);
	assert_eq!(choices.collect::<Vec<_>>(), [Choice::No; 3]);
}

#[test]
fn a_question_nobody_answers_opens_nothing() {
	let soon = Limits {
		answer: Duration::from_millis(50),
		..limits()
	};
	let mut asks = Asks::new("waits", Doors::default(), soon);
	asks.trial
		.until(|live| entries(live).contains(&agent("I look for it")));
	asks.reach(1, "docs.example.com", "To read it");
	assert!(asks.hear().0.contains("no answer"));

	let mut asks = Asks::at_work("waits");
	asks.reach(1, "docs.example.com", "To read it");
	let old = asks.asked();
	asks.trial.session.stop();
	assert!(asks.hear().0.contains("no answer"));
	let live = asks.trial.until(|live| live.ask.is_none());
	assert_eq!(questions(&live)[0].answer.as_deref(), Some(""));
	// Nor does a yes that comes late.
	asks.answer(&old, "Yes");

	let mut asks = Asks::at_work("waits");
	asks.reach(1, "docs.example.com", "To read it");
	asks.asked();
	asks.line
		.get_ref()
		.shutdown(std::net::Shutdown::Both)
		.unwrap();
	let live = asks.trial.until(|live| live.ask.is_none());
	assert_eq!(questions(&live)[0].answer.as_deref(), Some(""));
	assert_eq!(asks.said(), []);
}

/// Claude can leave a tool that takes long behind, and end its turn.
#[test]
fn a_question_outlives_the_turn_that_asked_it() {
	let mut asks = Asks::at_work("waits");
	asks.reach(1, "docs.example.com", "To read it");
	let ask = asks.asked();
	fs::write(asks.trial.folder.path().join("over"), "").unwrap();
	asks.trial.until(|live| {
		live.rested.is_some() && live.now == Now::Asking && live.spent.worked > Duration::ZERO
	});
	thread::sleep(Duration::from_millis(200));
	asks.answer(&ask, "Yes");
	assert!(asks.hear().1);
	asks.trial.until(|live| {
		let prompts = asks.trial.received("session/prompt");
		live.now == WELL && prompts.len() == 2 && prompts[1].to_string().contains("is open now")
	});
}

#[test]
fn a_page_is_read_once_its_host_is_open() {
	let asks = Asks::new("page", Doors::default(), limits());
	let live = asks.trial.until(|live| live.ask.is_some());
	let [question] = &questions(&live)[..] else {
		panic!("{live:#?}");
	};
	assert_eq!(question.options, ["Yes", "No"]);
	assert_eq!(question.reaching.as_ref().unwrap().why, PAGE);
	asks.answer(live.ask.as_ref().unwrap(), "Yes");
	let live = asks.trial.until(|live| live.now == WELL);
	assert!(entries(&live).iter().any(
		|entry| matches!(entry, Entry::Agent { text } if text.contains("\"optionId\":\"yes\""))
	));

	let refuses = Doors {
		refuses: true,
		..Doors::default()
	};
	for (doors, said) in [(Doors::default(), "No"), (refuses, "Yes")] {
		let asks = Asks::new("page", doors, limits());
		asks.answer(&asks.asked(), said);
		let live = asks.trial.until(|live| {
			let is_said = |entry: &Arc<Entry>| matches!(&**entry, Entry::Agent { .. });
			live.conversation.entries.iter().any(is_said)
		});
		assert!(!format!("{:?}", entries(&live)).contains("\\\"optionId\\\":\\\"yes\\\""));
	}
}
