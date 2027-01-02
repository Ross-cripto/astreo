//! The whole part against an agent that is not one: this same program, which plays a script.

mod hosts;

use crate::testing::PATIENCE;
use std::{
	env, fs,
	io::{BufRead, Write, stdin, stdout},
	path::{Path, PathBuf},
	process::{self, Command},
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
		mpsc::{Receiver, channel},
	},
	thread,
	time::{Duration, Instant, SystemTime},
};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{session::Limits, *};
use crate::{
	Agent, Context, Conversation, Duty, Entry, Outcome, PlanStep, Question, QuestionId, Step, Work,
	limits::Attempt,
};

const SCRIPT: &str = "ASTREO_FAKE_AGENT";
const LOG: &str = "ASTREO_FAKE_LOG";

// The agent.

#[test]
#[ignore = "it is the program the other tests run"]
fn fake_agent() {
	let Ok(script) = env::var(SCRIPT) else { return };
	// The test runner leaves a line half written.
	println!();
	let log = PathBuf::from(env::var_os(LOG).unwrap());
	let life = fs::read_to_string(&log)
		.unwrap_or_default()
		.matches("\"initialize\"")
		.count()
		+ 1;
	let mut fake = Fake {
		log,
		life,
		script: script.clone(),
		access: "agent".into(),
		plans: "default".into(),
	};
	match script.as_str() {
		"work" => play_work(&mut fake),
		"talk" => play_talk(&mut fake),
		"permission" => play_permission(&mut fake),
		"question" => play_question(&mut fake),
		"plan" => play_plan(&mut fake),
		"waits" => hosts::play_waiting(&mut fake),
		"page" => hosts::play_page(&mut fake),
		"late" => play_late(&mut fake),
		"never begins" => play_never_beginning(&mut fake),
		"deaf" => play_deaf(&mut fake),
		"crash" => play_crash(&mut fake),
		"crash at once" => play_crash_at_once(&mut fake),
		"quota" => play_quota(&mut fake),
		"offline" => play_offline(&mut fake),
		"alone" => play_alone(&mut fake),
		"codex patch" => play_patch(&mut fake),
		"codex compacts" => play_compacting(&mut fake),
		"codex at work" => play_at_work(&mut fake),
		"hold" => play_hold(&mut fake),
		"fails" => play_fails(&mut fake),
		"mute" => loop {
			thread::sleep(Duration::from_secs(1));
		},
		_ => {}
	}
	loop {
		let prompt = fake.wait("session/prompt");
		fake.end(&prompt);
	}
}

struct Fake {
	log: PathBuf,
	life: usize,
	script: String,
	/// The two modes of Codex.
	access: String,
	plans: String,
}

impl Fake {
	fn send(&self, message: Value) {
		let mut out = stdout().lock();
		writeln!(out, "{message}").unwrap();
		out.flush().unwrap();
	}

	fn reply(&self, to: &Value, result: Value) {
		self.send(json!({ "jsonrpc": "2.0", "id": to["id"], "result": result }));
	}

	fn fail(&self, to: &Value, error: Value) {
		self.send(json!({ "jsonrpc": "2.0", "id": to["id"], "error": error }));
	}

	fn end(&self, prompt: &Value) {
		// Long enough to be seen.
		thread::sleep(Duration::from_millis(80));
		self.reply(prompt, json!({ "stopReason": "end_turn" }));
	}

	fn tell(&self, update: Value) {
		let params = json!({ "sessionId": "s1", "update": update });
		self.send(json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }));
	}

	fn says(&self, id: &str, text: &str) {
		let content = json!({ "type": "text", "text": text });
		self.tell(
			json!({ "sessionUpdate": "agent_message_chunk", "messageId": id, "content": content }),
		);
	}

	fn ask(&self, method: &str, params: Value) {
		self.send(json!({ "jsonrpc": "2.0", "id": 900, "method": method, "params": params }));
	}

	/// Does what every agent does until the one that is waited for arrives. An answer has no method.
	fn wait(&mut self, method: &str) -> Value {
		loop {
			let mut line = String::new();
			if stdin().lock().read_line(&mut line).unwrap() == 0 {
				process::exit(0);
			}
			let mut log = fs::File::options()
				.create(true)
				.append(true)
				.open(&self.log)
				.unwrap();
			log.write_all(line.as_bytes()).unwrap();
			let message: Value = serde_json::from_str(&line).unwrap();
			let name = message["method"].as_str().unwrap_or_default();
			if name == method {
				return message;
			}
			match name {
				"initialize" => self.reply(
					&message,
					json!({
						"protocolVersion": 1,
						"agentCapabilities": { "loadSession": true, "sessionCapabilities": { "resume": {} }, "quota": {} },
						"_meta": { "steering": { "supported": true } },
					}),
				),
				"session/new" if self.script == "signed out" => {
					self.fail(
						&message,
						json!({ "code": -32000, "message": "Authentication required" }),
					);
				}
				"session/new" => {
					let mut session = self.settings("default");
					session["sessionId"] = "s1".into();
					self.reply(&message, session);
				}
				"session/resume" if self.script == "forgets" => {
					self.fail(
						&message,
						json!({ "code": -32002, "message": "Resource not found" }),
					);
				}
				"session/load" => {
					play_history(self);
					self.reply(&message, self.settings("default"));
				}
				"session/resume" => self.reply(&message, self.settings("default")),
				"_session/steering" => {
					self.reply(&message, json!({ "outcome": "promptRequired" }));
				}
				"quota/status" => self.reply(&message, quota("five_hour", "PT5H", 40.)),
				"session/set_config_option" => {
					let value = message["params"]["value"].as_str().unwrap();
					match message["params"]["configId"].as_str() {
						Some("collaboration_mode") => self.plans = value.into(),
						_ => self.access = value.into(),
					}
					self.reply(&message, self.settings(value));
				}
				_ => {}
			}
		}
	}

	fn settings(&self, mode: &str) -> Value {
		if !self.script.starts_with("codex") {
			let mut settings = settings(mode);
			if self.script == "loose" {
				let mode = &mut settings["configOptions"][0];
				mode["currentValue"] = "bypassPermissions".into();
				mode["options"].as_array_mut().unwrap().remove(0);
			}
			return settings;
		}
		let option = |id: &str, now: &str, values: &[&str]| {
			let values = values.iter().map(|it| json!({ "value": it, "name": it }));
			let values: Vec<_> = values.collect();
			json!({ "id": id, "type": "select", "currentValue": now, "options": values })
		};
		let access: &[_] = match &*self.script {
			"codex loose" => &["agent", "agent-full-access"],
			_ => &["agent", "agent-full-access", "external-sandbox"],
		};
		json!({ "configOptions": [
			option("mode", &self.access, access),
			option("collaboration_mode", &self.plans, &["default", "plan"]),
		]})
	}
}

fn quota(meter: &str, window: &str, used: f64) -> Value {
	let meter = json!({
		"meterId": meter, "usedPercent": used, "window": window, "resetsAt": "2100-01-01T00:00:00Z",
	});
	json!({ "pools": [{ "poolId": "plan", "meters": [meter] }] })
}

fn settings(mode: &str) -> Value {
	let modes = ["default", "plan", "bypassPermissions"];
	let modes = modes.map(|mode| json!({ "value": mode, "name": mode }));
	let models = [json!({ "value": "opus", "name": "Opus" })];
	json!({ "configOptions": [
		{ "id": "mode", "category": "mode", "type": "select", "currentValue": mode, "options": modes },
		{ "id": "model", "category": "model", "type": "select", "currentValue": "opus", "options": models },
	]})
}

fn play_work(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let folder = prompt["params"]["prompt"][0]["text"]
		.as_str()
		.unwrap()
		.to_owned();
	let thought = json!({ "type": "text", "text": "**Reading the code**\n\nFirst" });
	fake.tell(json!({ "sessionUpdate": "agent_thought_chunk", "content": thought }));
	// It thinks until the test has seen it.
	while !Path::new(&folder).join("seen").exists() {
		thread::sleep(Duration::from_millis(5));
	}
	fake.says("m1", "I will ");
	fake.says("m1", "change it.");
	fake.tell(json!({ "sessionUpdate": "plan", "entries": [
		{ "content": "Change it", "priority": "medium", "status": "in_progress" },
		{ "content": "Try it", "priority": "medium", "status": "pending" },
	]}));
	for (id, file) in [("r1", "a.rs"), ("r2", "b.rs")] {
		fake.tell(json!({
			"sessionUpdate": "tool_call", "toolCallId": id, "title": "Read", "kind": "read", "status": "pending",
			"locations": [{ "path": format!("{folder}/{file}") }],
		}));
		fake.tell(
			json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed" }),
		);
	}
	let diff = |old: Value, new: &str| json!([{ "type": "diff", "path": format!("{folder}/a.rs"), "oldText": old, "newText": new }]);
	fake.tell(json!({
		"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Write a.rs", "kind": "edit",
		"status": "pending", "content": diff(Value::Null, "one\ntwo\n"),
	}));
	fake.tell(
		json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed" }),
	);
	// What really changed comes after, when the agent looks at the file.
	fake.tell(json!({
		"sessionUpdate": "tool_call_update", "toolCallId": "e1", "content": diff("one\n2\n".into(), "one\ntwo\n"),
	}));
	fake.tell(json!({
		"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Terminal", "kind": "execute",
		"status": "pending", "rawInput": {},
	}));
	fake.tell(json!({
		"sessionUpdate": "tool_call_update", "toolCallId": "c1", "title": "cargo test",
		"rawInput": { "command": "cargo test" },
	}));
	thread::sleep(Duration::from_millis(1600));
	let output = "test result: ok. 4 passed; 0 failed; 0 ignored\n";
	fake.tell(json!({
		"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
		"_meta": { "terminal_output_delta": { "data": output }, "terminal_exit": { "exit_code": 0 } },
	}));
	fake.tell(json!({ "sessionUpdate": "plan", "entries": [
		{ "content": "Change it", "priority": "medium", "status": "completed" },
		{ "content": "Try it", "priority": "medium", "status": "completed" },
	]}));
	fake.tell(json!({ "sessionUpdate": "usage_update", "used": 50, "size": 200 }));
	for tokens in [1_000, 250] {
		let usage = json!({ "totalTokens": tokens, "outputTokens": 50 });
		fake.tell(json!({ "sessionUpdate": "token_usage", "model": "opus", "usage": usage }));
	}
	fake.tell(json!({ "sessionUpdate": "something_of_the_future", "x": 1 }));
	fake.says("m2", "Done.");
	fake.end(&prompt);
}

fn play_talk(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	for _ in 0..500 {
		fake.says("m1", "word ");
		thread::sleep(Duration::from_millis(1));
	}
	fake.end(&prompt);
}

/// The first time it never ends what it does.
fn play_at_work(fake: &mut Fake) {
	if fake.life == 1 {
		fake.wait("session/prompt");
		fake.says("m1", "I look for it");
		fake.wait("nothing");
	}
}

fn play_permission(fake: &mut Fake) {
	let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
	for (call, command) in [("c1", "npm install"), ("c2", "rm -rf build")] {
		let prompt = fake.wait("session/prompt");
		let tool = json!({
			"toolCallId": call, "title": command, "kind": "execute", "status": "pending",
			"rawInput": { "command": command },
		});
		let mut told = tool.clone();
		told["sessionUpdate"] = "tool_call".into();
		fake.tell(told);
		fake.ask("session/request_permission", json!({
			"sessionId": "s1", "toolCall": tool,
			"options": [option("yes", "allow_once"), option("always", "allow_always"), option("no", "reject_once")],
		}));
		let answer = fake.wait("");
		let yes = answer["result"]["outcome"]["optionId"] == "yes";
		let status = if yes { "completed" } else { "failed" };
		fake.tell(
			json!({ "sessionUpdate": "tool_call_update", "toolCallId": call, "status": status }),
		);
		fake.end(&prompt);
	}
}

fn play_question(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	fake.ask("elicitation/create", json!({
		"sessionId": "s1", "mode": "form", "message": "What should src/main.rs:2 print?",
		"requestedSchema": { "type": "object", "properties": {
			"question_0": { "type": "string", "oneOf": [{ "const": "Hi", "title": "Hi" }, { "const": "Bye", "title": "Bye" }] },
			"question_0_custom": { "type": "string", "title": "Other" },
		}},
	}));
	let answer = fake.wait("");
	fake.says(
		"m1",
		&answer["result"]["content"]["question_0_custom"].to_string(),
	);
	fake.end(&prompt);
}

fn play_plan(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
	fake.ask("session/request_permission", json!({
		"sessionId": "s1",
		"toolCall": { "toolCallId": "p1", "title": "Ready to code?", "kind": "switch_mode", "rawInput": { "plan": "# The plan" } },
		"options": [option("exit-plan-auto", "allow_always"), option("exit-plan-bypass", "allow_always"), option("exit-plan-default", "allow_once"), option("reject", "reject_once")],
	}));
	fake.wait("");
	fake.reply(&prompt, json!({ "stopReason": "cancelled" }));
}

/// The first message that arrives while it works gets in, and the second is too late.
fn play_late(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	fake.says("m1", "working");
	let steer = fake.wait("_session/steering");
	fake.reply(&steer, json!({ "outcome": "injected" }));
	fake.says("m2", "I got it");
	let steer = fake.wait("_session/steering");
	fake.reply(&steer, json!({ "outcome": "promptRequired" }));
	fake.end(&prompt);
}

/// It takes another message and fails before it has read any of them.
fn play_never_beginning(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let steer = fake.wait("_session/steering");
	fake.reply(&steer, json!({ "outcome": "injected" }));
	let data = json!({ "errorKind": "server_error" });
	let message = "Internal error: Connection refused (ECONNREFUSED)";
	fake.fail(
		&prompt,
		json!({ "code": -32603, "message": message, "data": data }),
	);
}

/// It does not stop when it is told to, nor ends when it is closed.
#[expect(
	clippy::zombie_processes,
	reason = "what it leaves behind is what is tried"
)]
fn play_deaf(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	if fake.life == 1 {
		let child = Command::new("sleep").arg("600").spawn().unwrap();
		fake.tell(json!({
			"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "sleep", "kind": "execute",
			"status": "in_progress", "rawInput": { "command": format!("sleep {}", child.id()) },
		}));
		loop {
			thread::sleep(Duration::from_secs(1));
		}
	}
	fake.says("m9", "Here again");
	fake.end(&prompt);
}

fn play_crash(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	if fake.life == 1 {
		fake.says("m1", "Let me see");
		fake.tell(json!({
			"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "make", "kind": "execute",
			"status": "in_progress", "rawInput": { "command": "make" },
		}));
		thread::sleep(Duration::from_millis(100));
		eprintln!("Segmentation fault");
		process::exit(139);
	}
	fake.says(
		"m2",
		prompt["params"]["prompt"][0]["text"].as_str().unwrap(),
	);
	fake.end(&prompt);
}

fn play_crash_at_once(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	if fake.life == 1 {
		process::exit(1);
	}
	fake.says(
		"m1",
		&prompt["params"]["prompt"]
			.as_array()
			.unwrap()
			.len()
			.to_string(),
	);
	fake.end(&prompt);
}

fn play_quota(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let data = json!({ "rateLimit": { "resetsAt": 1_800_000_000 } });
	fake.fail(
		&prompt,
		json!({ "code": -32003, "message": "Quota exceeded", "data": data }),
	);
}

fn play_offline(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let said = "API Error: Connection refused (ECONNREFUSED)";
	fake.says("m1", said);
	let message = format!("Internal error: {said}");
	let data = json!({ "errorKind": "server_error" });
	fake.fail(
		&prompt,
		json!({ "code": -32603, "message": message, "data": data }),
	);
}

fn play_alone(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	fake.end(&prompt);
	thread::sleep(Duration::from_millis(100));
	fake.says("m1", "The server is up.");
}

/// It makes room before it reads what was said, and its account ends there.
fn play_compacting(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	fake.tell(json!({
		"sessionUpdate": "tool_call", "toolCallId": "c1", "kind": "think",
		"title": "Compact conversation", "status": "in_progress",
	}));
	fake.fail(
		&prompt,
		json!({ "code": -32000, "message": "Authentication required" }),
	);
}

/// A patch with two files, one of which it deletes. A no ends the turn, and then it tries another.
fn play_patch(fake: &mut Fake) {
	let config = env::var("CODEX_CONFIG").unwrap();
	let mut folder = PathBuf::new();
	let option = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
	for (call, files) in [("f1", ["a.rs", "key"]), ("f2", ["a.rs", "b.rs"])] {
		let prompt = fake.wait("session/prompt");
		if call == "f1" {
			folder = prompt["params"]["prompt"][0]["text"]
				.as_str()
				.unwrap()
				.into();
		}
		fake.says(call, &config);
		let places = files.map(|file| json!({ "path": folder.join(file) }));
		let diff = |file: &str, kind: &str, old: Value, new: &str| {
			json!({
				"type": "diff", "path": folder.join(file), "oldText": old, "newText": new,
				"_meta": { "kind": kind },
			})
		};
		fake.tell(json!({
			"sessionUpdate": "tool_call", "toolCallId": call, "title": "Editing files",
			"kind": "edit", "status": "in_progress", "locations": places,
			"content": [
				diff(files[0], "add", Value::Null, "one\n"),
				diff(files[1], "delete", "two\n".into(), ""),
			],
		}));
		fake.ask(
			"session/request_permission",
			json!({
				"sessionId": "s1",
				"toolCall": { "toolCallId": call, "title": "Edit files", "kind": "edit", "locations": places },
				"options": [
					option("allow_once", "allow_once"), option("allow_for_session", "allow_always"),
					option("cancel", "reject_once"),
				],
			}),
		);
		let answer = fake.wait("");
		let yes = answer["result"]["outcome"]["optionId"] == "allow_once";
		let (status, reason) = if yes {
			("completed", "end_turn")
		} else {
			("failed", "cancelled")
		};
		fake.tell(
			json!({ "sessionUpdate": "tool_call_update", "toolCallId": call, "status": status }),
		);
		fake.reply(&prompt, json!({ "stopReason": reason }));
	}
}

/// It works until it is stopped, and says what it is told to go on with.
fn play_hold(fake: &mut Fake) {
	let prompt = fake.wait("session/prompt");
	let week = quota("seven_day", "P7D", 96.);
	fake.send(json!({ "jsonrpc": "2.0", "method": "quota/status_update", "params": week }));
	fake.says("m1", "half");
	fake.wait("session/cancel");
	fake.reply(&prompt, json!({ "stopReason": "cancelled" }));
	let prompt = fake.wait("session/prompt");
	let parts = prompt["params"]["prompt"].as_array().unwrap();
	let parts: Vec<_> = (parts.iter())
		.filter_map(|part| part["text"].as_str())
		.collect();
	fake.says("m2", &parts.join(" | "));
	fake.end(&prompt);
}

/// The same command fails twice, with other times, and another does once. Then the first goes well.
fn play_fails(fake: &mut Fake) {
	let runs = |fake: &Fake, id: &str, command: &str, status: &str, said: &str| {
		let said = json!([{ "type": "content", "content": { "type": "text", "text": said } }]);
		fake.tell(json!({
			"sessionUpdate": "tool_call", "toolCallId": id, "title": command, "kind": "execute",
			"status": status, "rawInput": { "command": command }, "content": said,
		}));
	};
	let prompt = fake.wait("session/prompt");
	runs(fake, "c1", "npm test", "failed", "3 failed in 2.1s");
	runs(fake, "c2", "make", "failed", "no rule");
	runs(fake, "c3", "npm test", "failed", "3 failed in 4.7s");
	fake.says("m1", "again");
	fake.wait("_session/steering");
	runs(fake, "c4", "npm test", "completed", "all good");
	fake.says("m2", "well");
	fake.end(&prompt);
}

fn play_history(fake: &Fake) {
	let text = |text: &str| json!({ "type": "text", "text": text });
	fake.tell(
		json!({ "sessionUpdate": "user_message_chunk", "messageId": "u1", "content": text("Fix it") }),
	);
	fake.tell(json!({
		"sessionUpdate": "tool_call", "toolCallId": "h1", "title": "make", "kind": "execute",
		"status": "completed", "rawInput": { "command": "make" },
	}));
	fake.says("m1", "Fixed.");
}

// The tests.

struct Trial {
	session: Session,
	pictures: Receiver<Live>,
	folder: TempDir,
}

fn start(folder: &Path, session: Option<&str>) -> Start {
	Start {
		agent: Agent::Claude,
		folder: folder.into(),
		boxed: true,
		mode: Mode::Free,
		instructions: Some("Be kind".into()),
		tools: None,
		hosts: None,
		bare: false,
		strange: false,
		judge: None,
		duty: Duty::Writes,
		model: None,
		effort: None,
		session: session.map(Arc::from),
		conversation: Arc::default(),
		answered: Vec::new(),
		said: Vec::new(),
		unfinished: false,
	}
}

fn limits() -> Limits {
	Limits {
		start: Duration::from_secs(20),
		stop: Duration::from_millis(300),
		quiet: Duration::from_millis(200),
		close: Duration::from_millis(200),
		..Limits::default()
	}
}

fn open(script: &str) -> Trial {
	open_with(script, |_| {}, limits())
}

fn open_with(script: &str, change: impl FnOnce(&mut Start), limits: Limits) -> Trial {
	let folder = tempfile::tempdir().unwrap();
	let mut start = start(folder.path(), None);
	change(&mut start);
	let mut command = Command::new(env::current_exe().unwrap());
	command
		.args([
			"--exact",
			"agent::tests::fake_agent",
			"--ignored",
			"--nocapture",
		])
		.env("PATH", "/usr/bin:/bin")
		.env(SCRIPT, script)
		.env(LOG, folder.path().join("log"));
	let (tell, pictures) = channel();
	let session = Session::with(command, start, limits, move |live| tell.send(live).is_ok());
	Trial {
		session,
		pictures,
		folder,
	}
}

impl Trial {
	fn say(&self, text: &str) {
		self.session.say(text.into());
	}

	#[track_caller]
	fn until(&self, mut done: impl FnMut(&Live) -> bool) -> Live {
		let end = Instant::now() + PATIENCE;
		let mut last = None;
		loop {
			match self
				.pictures
				.recv_timeout(end.saturating_duration_since(Instant::now()))
			{
				Ok(live) if done(&live) => return live,
				Ok(live) => last = Some(live),
				Err(_) => panic!("it never got there: {last:#?}"),
			}
		}
	}

	/// The end of the turn of the first thing that was said. It can be over before it is seen to work.
	#[track_caller]
	fn rested(&self) -> Live {
		self.until(|live| {
			let prompts = || self.received("session/prompt").len();
			matches!(live.now, Now::Idle { .. }) && live.unsent.is_empty() && prompts() == 1
		})
	}

	fn received(&self, method: &str) -> Vec<Value> {
		let log = fs::read_to_string(self.folder.path().join("log")).unwrap_or_default();
		let messages = log
			.lines()
			.map(|line| serde_json::from_str::<Value>(line).unwrap());
		messages
			.filter(|message| message["method"] == method)
			.collect()
	}
}

fn entries(live: &Live) -> Vec<Entry> {
	live.conversation
		.entries
		.iter()
		.map(|entry| (**entry).clone())
		.collect()
}

fn agent(text: &str) -> Entry {
	Entry::Agent { text: text.into() }
}

fn person(text: &str) -> Entry {
	Entry::Person { text: text.into() }
}

fn steps(live: &Live) -> Vec<Step> {
	let works = live
		.conversation
		.entries
		.iter()
		.filter_map(|entry| match &**entry {
			Entry::Work(work) => Some(work),
			_ => None,
		});
	Work::together(works).steps
}

const WELL: Now = Now::Idle { trouble: None };

#[test]
fn what_it_does_becomes_the_conversation() {
	let trial = open("work");
	let folder = trial.folder.path().to_str().unwrap().to_owned();
	let began = Instant::now();
	trial.say(&folder);
	trial.until(|live| {
		live.now
			== Now::Working {
				doing: Doing::Thinking {
					about: "Reading the code".into(),
				},
				step: None,
			}
	});
	fs::write(trial.folder.path().join("seen"), "").unwrap();
	let running = trial.until(|live| {
		matches!(&live.now, Now::Working { doing: Doing::Running { line }, .. } if line == "cargo test")
	});
	assert!(matches!(&running.now, Now::Working { step: Some(step), .. } if step == "Change it"));
	let worked = SystemTime::now();

	let live = trial.until(|live| live.now == WELL && live.conversation.entries.len() > 2);
	assert!(live.rested.is_some_and(|rested| rested > worked));
	let took = began.elapsed().as_secs_f32();
	let said = entries(&live);
	assert_eq!(said[0], person(&folder));
	assert_eq!(said[1], agent("I will change it."));
	assert_eq!(said[3..], [agent("Done.")]);
	let Entry::Work(work) = &said[2] else {
		panic!("{said:?}")
	};
	assert_eq!(work.files, 1);
	assert!((2..=took.round() as u64).contains(&work.seconds));
	let done = |text: &str| PlanStep {
		text: text.into(),
		done: true,
	};
	assert_eq!(
		work.steps[0],
		Step::Plan {
			steps: vec![done("Change it"), done("Try it")]
		}
	);
	assert!(matches!(&work.steps[1], Step::Look { files, searches, .. }
		if *files == ["a.rs", "b.rs"] && searches.is_empty()));
	assert!(
		matches!(&work.steps[2], Step::Edit { path, added: 1, removed: 1, .. } if path == "a.rs")
	);
	assert!(
		matches!(&work.steps[3], Step::Tests { line, passed: 4, failed: 0, seconds }
		if line == "cargo test" && (1.5..took).contains(seconds))
	);
	assert_eq!(work.steps.len(), 4);
	assert_eq!(
		live.conversation.context,
		Context {
			used: 50,
			total: 200
		}
	);
	assert_eq!(live.conversation.model, "Opus");
	assert_eq!(live.session.as_deref(), Some("s1"));
	assert_eq!(live.spent.tokens, 1_250);
	assert!(live.spent.worked >= Duration::from_millis(1_500));
}

#[test]
fn a_message_that_grows_is_told_without_haste_and_copies_only_itself() {
	let trial = open("talk");
	trial.say("Talk");
	let (began, mut pictures) = (Instant::now(), Vec::new());
	let last = trial.until(|live| {
		pictures.push(live.clone());
		live.now == WELL && live.conversation.entries.len() == 2
	});
	let most = began.elapsed().as_millis() / 33 + 2;
	assert!(
		pictures.len() as u128 <= most,
		"{} pictures, {most} at most",
		pictures.len()
	);
	assert_eq!(entries(&last)[1], agent(&"word ".repeat(500)));
	let growing = pictures
		.iter()
		.filter(|live| live.conversation.entries.len() == 2);
	let growing: Vec<_> = growing.collect();
	assert!(growing.len() > 3);
	for live in growing {
		assert!(Arc::ptr_eq(
			&live.conversation.entries[0],
			&last.conversation.entries[0]
		));
	}
}

#[test]
fn a_judge_answers_before_the_person() {
	let judge = Judge::new(|action, _| match action {
		Action::Try(Attempt::Run(line)) if line == "npm install" => Ruling::Go,
		Action::Try(Attempt::Run(line)) => Ruling::Stop {
			why: format!("not {line}"),
		},
		other => panic!("{other:?}"),
	});
	let trial = open_with("permission", |start| start.judge = Some(judge), limits());
	trial.say("Install it");
	trial.rested();
	trial.say("Clean it");
	// The reason goes to the agent by itself, and the person is not shown it.
	let live = trial.until(|live| live.now == WELL && steps(live).len() == 2);
	let end = Instant::now() + PATIENCE;
	let steered = loop {
		let steered = trial.received("_session/steering");
		if !steered.is_empty() || Instant::now() > end {
			break steered;
		}
		thread::sleep(Duration::from_millis(20));
	};
	assert_eq!(live.unsent.len(), 0);
	let said = entries(&live);
	assert_eq!(
		said.iter()
			.filter(|it| matches!(it, Entry::Person { .. }))
			.count(),
		2
	);
	assert_eq!(
		steps(&live)[1],
		Step::Stopped {
			line: "rm -rf build".into()
		}
	);
	assert!(steered[0].to_string().contains("not rm -rf build"));
	let asked = &trial.received("session/new")[0]["params"];
	assert_eq!(asked["systemPrompt"]["content"][0]["text"], "Be kind");
	let asked = &asked["_meta"];
	let asked = &asked["claudeCode"]["options"];
	assert_eq!(asked["settings"]["permissions"]["ask"][0], "Bash");
	// Nothing that the project says for Claude runs something else in its place.
	let variables = &asked["settings"]["env"];
	assert_eq!(variables["CLAUDE_CODE_SHELL_PREFIX"], "");
	assert_eq!(variables["PATH"], "/usr/bin:/bin");
	assert_eq!(asked["managedSettings"]["allowManagedHooksOnly"], true);
	assert_eq!(asked["strictMcpConfig"], true);
}

/// Lets anything through but what touches a file with that name.
fn not_the_key(start: &mut Start) {
	start.agent = Agent::Codex;
	start.judge = Some(Judge::new(|action, _| match action {
		Action::Try(Attempt::Delete(file)) if file.ends_with("/key") => Ruling::Stop {
			why: "not the key".into(),
		},
		Action::Try(Attempt::Write(_) | Attempt::Delete(_)) => Ruling::Go,
		Action::Search(_) => Ruling::Ask(None),
		other => panic!("{other:?}"),
	}));
}

#[test]
fn a_patch_of_codex_is_judged_whole_and_it_goes_on_after_a_no() {
	let trial = open_with("codex patch", not_the_key, limits());
	trial.say(trial.folder.path().to_str().unwrap());
	// The turn ended with the no, so why it was goes at the start of another.
	let live = trial.until(|live| live.now == WELL && steps(live).len() == 3);
	let prompts = trial.received("session/prompt");
	assert_eq!(prompts.len(), 2);
	assert!(prompts[1].to_string().contains("not the key"));
	assert_eq!(live.mode, Mode::Free);
	let steps = steps(&live);
	assert!(matches!(&steps[0], Step::Stopped { .. }));
	assert!(
		matches!(&steps[1..], [Step::Edit { path: one, .. }, Step::Edit { path: two, .. }] if one == "a.rs" && two == "b.rs")
	);
	let people = entries(&live)
		.into_iter()
		.filter(|entry| matches!(entry, Entry::Person { .. }));
	assert_eq!(people.count(), 1);

	let Entry::Agent { text } = &entries(&live)[1] else {
		panic!("{live:#?}");
	};
	let config: Value = serde_json::from_str(text).unwrap();
	assert_eq!(config["sandbox_mode"], "read-only");
	assert_eq!(config["web_search"], "disabled");
	let changes: Vec<_> = trial
		.received("session/set_config_option")
		.iter()
		.map(|change| change["params"]["value"].clone())
		.collect();
	assert_eq!(changes, ["external-sandbox"]);
}

#[test]
fn codex_plans_without_leaving_the_judge() {
	let trial = open_with("codex", not_the_key, limits());
	trial.until(|live| live.now == WELL);
	for (turn, mode) in [Mode::Plan, Mode::Careful].into_iter().enumerate() {
		trial.session.set_mode(mode);
		trial.say("Look at it");
		let prompts = || trial.received("session/prompt").len();
		let live =
			trial.until(|live| live.now == WELL && live.unsent.is_empty() && prompts() > turn);
		assert_eq!(live.mode, mode);
	}
	let values: Vec<_> = trial
		.received("session/set_config_option")
		.iter()
		.map(|change| change["params"]["value"].clone())
		.collect();
	assert_eq!(values, ["external-sandbox", "plan", "default"]);
}

fn searching(start: &mut Start, may: &Arc<AtomicBool>) {
	let may = may.clone();
	start.agent = Agent::Codex;
	start.judge = Some(Judge::new(move |action, _| match action {
		Action::Search(_) if !may.load(Ordering::Relaxed) => Ruling::Ask(None),
		_ => Ruling::Go,
	}));
}

/// Codex does not ask before it searches, so what the person changes has to reach the program.
#[test]
fn codex_starts_again_when_it_may_search_or_not_any_more() {
	let may = Arc::new(AtomicBool::new(false));
	let trial = open_with("codex", |start| searching(start, &may), limits());
	trial.until(|live| live.now == WELL);
	let started = || trial.received("initialize").len();

	trial.session.rules_changed();
	trial.say("One");
	trial.until(|live| live.now == WELL && trial.received("session/prompt").len() == 1);
	assert_eq!(started(), 1);

	// While it rests nothing starts until there is something to do.
	may.store(true, Ordering::Relaxed);
	trial.session.rules_changed();
	trial.say("Two");
	trial.until(|live| live.now == WELL && trial.received("session/prompt").len() == 2);
	assert_eq!(started(), 2);

	let trial = open_with("codex at work", |start| searching(start, &may), limits());
	trial.say("One");
	trial.until(|live| entries(live).contains(&agent("I look for it")));
	may.store(false, Ordering::Relaxed);
	trial.session.rules_changed();
	let live = trial.until(|live| live.now == WELL && trial.received("session/prompt").len() == 2);
	// It goes on by itself, in the same session and without a word of the person's.
	assert_eq!(trial.received("session/resume").len(), 1);
	assert_eq!(entries(&live), [person("One"), agent("I look for it")]);
}

#[test]
fn nobody_does_anything_when_it_would_not_ask() {
	for (script, agent) in [("codex loose", Agent::Codex), ("loose", Agent::Claude)] {
		let start = |start: &mut Start| {
			not_the_key(start);
			start.agent = agent;
			start.boxed = true;
		};
		let trial = open_with(script, start, limits());
		trial.say("Change it");
		let live = trial.until(|live| matches!(live.now, Now::Gone { .. }));
		assert!(matches!(
			live.now,
			Now::Gone {
				trouble: Some(Trouble::NotStarted { .. })
			}
		));
		assert_eq!(live.unsent.len(), 1);
		assert!(trial.received("session/prompt").is_empty());
	}
}

#[test]
fn a_permission_waits_for_the_person() {
	let trial = open("permission");
	trial.say("Install");
	let live = trial.until(|live| live.now == Now::Asking);
	let ask = live.ask.unwrap();
	let choices = vec![Choice::Yes, Choice::YesAlways, Choice::No];
	let wants = Doing::Running {
		line: "npm install".into(),
	};
	assert_eq!(ask.kind, AskKind::Permission { wants, choices });
	assert_eq!(live.conversation.open_question().unwrap().id, ask.question);
	trial.session.answer(ask.question, vec!["yes".into()]);
	let live = trial.until(|live| live.now == WELL);
	assert!(
		matches!(&steps(&live)[..], [Step::Command { outcome: Some(outcome), .. }] if outcome.good)
	);

	trial.say("Clean");
	let ask = trial.until(|live| live.now == Now::Asking).ask.unwrap();
	trial.session.answer(ask.question, vec!["no".into()]);
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(
		steps(&live)[1],
		Step::Stopped {
			line: "rm -rf build".into()
		}
	);
	assert_eq!(live.conversation.open_question(), None);
}

#[test]
fn with_a_judge_a_yes_is_for_one_time() {
	let asks = |start: &mut Start| start.judge = Some(Judge::new(|_, _| Ruling::Ask(None)));
	let trial = open_with("permission", asks, limits());
	trial.say("Install");
	let ask = trial.until(|live| live.now == Now::Asking).ask.unwrap();
	assert!(matches!(
		ask.kind,
		AskKind::Permission { choices, .. } if choices == [Choice::Yes, Choice::No]
	));
}

#[test]
fn a_question_is_answered_by_writing() {
	let trial = open("question");
	fs::create_dir(trial.folder.path().join("src")).unwrap();
	fs::write(
		trial.folder.path().join("src/main.rs"),
		"fn main() {\n\tprintln!();\n}\n",
	)
	.unwrap();
	trial.say("Print something");
	let live = trial.until(|live| live.now == Now::Asking);
	let question = live.conversation.open_question().unwrap();
	assert_eq!(question.text, "What should src/main.rs:2 print?");
	assert_eq!(question.options, ["Hi", "Bye"]);
	let about = question.about.as_ref().unwrap();
	assert_eq!(
		(&*about.path, about.number, &*about.code.text),
		("src/main.rs", 2, "\tprintln!();")
	);
	trial.say("Good morning");
	let live = trial.until(|live| live.now == WELL);
	let said = entries(&live);
	assert!(
		matches!(&said[1], Entry::Question(Question { answer: Some(answer), .. }) if answer == "Good morning")
	);
	assert_eq!(said[2..], [agent("\"Good morning\"")]);
}

#[test]
fn a_plan_is_read_before_it_is_accepted() {
	let trial = open_with("plan", |start| start.mode = Mode::Plan, limits());
	trial.say("Plan it");
	let live = trial.until(|live| live.now == Now::Asking);
	assert_eq!(live.mode, Mode::Plan);
	assert_eq!(
		live.ask.as_ref().unwrap().kind,
		AskKind::Plan {
			choices: vec![Choice::Yes, Choice::No]
		}
	);
	assert_eq!(entries(&live)[1], agent("# The plan"));
	// Writing something is a no with what to change, which goes when the turn ends.
	trial.say("Make it smaller");
	trial.until(|live| live.now == WELL && live.unsent.is_empty());
	let prompts = trial.received("session/prompt");
	assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "Make it smaller");
}

#[test]
fn a_yes_to_a_plan_gives_back_what_it_did_without_asking_before() {
	for (before, answer) in [
		(Mode::Free, "exit-plan-bypass"),
		(Mode::Careful, "exit-plan-default"),
	] {
		let trial = open_with("plan", |start| start.mode = before, limits());
		trial.session.set_mode(Mode::Plan);
		trial.say("Plan it");
		let live = trial.until(|live| live.now == Now::Asking);
		assert_eq!(live.mode, Mode::Plan);
		let question = live.ask.as_ref().unwrap().question;
		trial.session.answer(question, vec![answer.into()]);
		assert_eq!(trial.rested().mode, before);
	}
}

#[test]
fn what_is_written_while_it_works_arrives_now_or_in_the_next_turn() {
	let trial = open("late");
	trial.say("Start");
	trial.until(|live| live.conversation.entries.len() == 2);
	trial.say("And this");
	trial.until(|live| live.conversation.entries.len() == 4);
	trial.say("And that");
	trial.until(|live| live.now == WELL && live.unsent.is_empty());
	assert_eq!(trial.received("_session/steering").len(), 2);
	let prompts = trial.received("session/prompt");
	assert_eq!(prompts.len(), 2);
	assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "And that");
}

#[test]
fn what_went_into_a_turn_that_did_not_begin_is_said_again() {
	let trial = open("never begins");
	trial.say("One");
	trial.until(|live| matches!(live.now, Now::Working { .. }));
	trial.say("Two");
	let live = trial.until(|live| matches!(live.now, Now::Idle { trouble: Some(_) }));
	let said = |text: &str| Unsent::Said(text.into());
	assert_eq!(live.unsent, [said("One"), said("Two")]);
	trial.session.retry();
	trial.until(|live| live.now == WELL && live.unsent.is_empty());
	let again = &trial.received("session/prompt")[1]["params"]["prompt"];
	assert_eq!(
		(&again[0]["text"], &again[1]["text"]),
		(&json!("One"), &json!("Two"))
	);
}

#[test]
fn one_that_does_not_stop_is_ended_with_all_it_started() {
	let trial = open("deaf");
	trial.say("Wait");
	let live = trial.until(|live| {
		matches!(
			&live.now,
			Now::Working {
				doing: Doing::Running { .. },
				..
			}
		)
	});
	let Step::Command { line, .. } = &steps(&live)[0] else {
		panic!()
	};
	let child: i32 = line.strip_prefix("sleep ").unwrap().parse().unwrap();
	trial.session.stop();
	trial.until(|live| live.now == Now::Stopping);
	let live = trial.until(|live| live.now == Now::Gone { trouble: None });
	let interrupted = Some(Outcome {
		text: String::new(),
		good: false,
	});
	assert!(matches!(&steps(&live)[0], Step::Command { outcome, .. } if *outcome == interrupted));
	let child = rustix::process::Pid::from_raw(child).unwrap();
	let end = Instant::now() + PATIENCE;
	while rustix::process::test_kill_process(child).is_ok() {
		assert!(Instant::now() < end, "what it started is still there");
		thread::sleep(Duration::from_millis(10));
	}

	trial.say("Are you there?");
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(entries(&live).last(), Some(&agent("Here again")));
	assert_eq!(
		trial.received("session/resume")[0]["params"]["sessionId"],
		"s1"
	);
}

#[test]
fn after_a_crash_it_goes_on_where_it_was() {
	let trial = open("crash");
	trial.say("Build it");
	let live = trial.until(|live| matches!(live.now, Now::Gone { .. }));
	let said = "Segmentation fault".into();
	assert_eq!(
		live.now,
		Now::Gone {
			trouble: Some(Trouble::Died { said })
		}
	);
	assert!(
		matches!(&steps(&live)[0], Step::Command { outcome: Some(outcome), .. } if !outcome.good)
	);
	assert_eq!(
		(live.unsent.len(), live.session.as_deref()),
		(0, Some("s1"))
	);
	trial.session.retry();
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(
		entries(&live).last(),
		Some(&agent("Continue from where you left off."))
	);
}

#[test]
fn what_it_did_not_hear_is_said_again() {
	let trial = open("crash at once");
	trial.say("One");
	let live = trial.until(|live| matches!(live.now, Now::Gone { .. }));
	assert_eq!(live.unsent.len(), 1);
	trial.say("Two");
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(entries(&live), [person("One"), person("Two"), agent("2")]);
}

#[test]
fn comes_back_to_the_session_of_another_day() {
	let before = Arc::new(Conversation {
		entries: vec![Arc::new(person("Fix it")), Arc::new(agent("Fixed."))],
		..Conversation::default()
	});
	let trial = open_with(
		"",
		|start| {
			start.session = Some("s1".into());
			start.conversation = before.clone();
		},
		limits(),
	);
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(live.conversation.entries, before.entries);
	assert_eq!(trial.received("session/resume").len(), 1);

	// Without what was said, the agent tells it.
	let trial = open_with("", |start| start.session = Some("s1".into()), limits());
	let live = trial.until(|live| live.now == WELL);
	let said = entries(&live);
	assert_eq!((&said[0], &said[2]), (&person("Fix it"), &agent("Fixed.")));
	assert!(matches!(&said[1], Entry::Work(work) if work.steps.len() == 1 && work.ended));
}

#[test]
fn a_session_that_is_not_there_any_more_is_said() {
	let trial = open_with(
		"forgets",
		|start| {
			start.session = Some("old".into());
			start.conversation = Arc::new(Conversation {
				entries: vec![Arc::new(person("Hi"))],
				..Conversation::default()
			});
		},
		limits(),
	);
	trial.say("Go on");
	let live = trial.until(|live| matches!(live.now, Now::Idle { .. }));
	assert_eq!(
		live.now,
		Now::Idle {
			trouble: Some(Trouble::Forgot)
		}
	);
	assert_eq!((live.unsent.len(), live.session), (1, None));
	trial.session.retry();
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(
		(live.unsent.len(), live.session.as_deref()),
		(0, Some("s1"))
	);
}

#[test]
fn a_question_of_another_day_can_be_answered() {
	let question = Question {
		id: QuestionId(4),
		text: "Which one?".into(),
		options: vec!["A".into(), "B".into()],
		details: Vec::new(),
		about: None,
		reaching: None,
		answer: None,
	};
	let entry = Arc::new(Entry::Question(question));
	let trial = open_with(
		"",
		|start| {
			start.session = Some("s1".into());
			start.conversation = Arc::new(Conversation {
				entries: vec![entry],
				..Conversation::default()
			});
		},
		limits(),
	);
	trial.until(|live| live.now == WELL);
	trial.session.answer(QuestionId(4), vec!["B".into()]);
	let live = trial.rested();
	assert_eq!(live.conversation.open_question(), None);
	assert_eq!(
		trial.received("session/prompt")[0]["params"]["prompt"][0]["text"],
		"Which one?\n\nB"
	);
}

#[test]
fn what_was_said_is_not_lost_while_it_makes_room() {
	let trial = open_with("codex compacts", not_the_key, limits());
	trial.say("Hi");
	let live = trial.until(|live| matches!(live.now, Now::Gone { .. }));
	let trouble = Some(Trouble::SignedOut);
	assert_eq!((live.now, live.unsent.len()), (Now::Gone { trouble }, 1));
}

#[test]
fn says_why_it_cannot_work() {
	let trial = open("signed out");
	let live = trial.until(|live| live.now != Now::Starting);
	assert_eq!(
		live.now,
		Now::Gone {
			trouble: Some(Trouble::SignedOut)
		}
	);
	// That the program ends after it says nothing new.
	let next = trial.pictures.recv_timeout(Duration::from_millis(400));
	assert!(next.is_err(), "{next:?}");

	let trial = open("quota");
	trial.say("Hi");
	let live = trial.until(|live| matches!(live.now, Now::Idle { trouble: Some(_) }));
	let trouble = Trouble::NoQuota {
		resets_at: Some(1_800_000_000),
	};
	assert_eq!(
		(live.now, live.unsent.len()),
		(
			Now::Idle {
				trouble: Some(trouble)
			},
			1
		)
	);

	let trial = open("offline");
	trial.say("Hi");
	let live = trial.until(|live| matches!(live.now, Now::Idle { trouble: Some(_) }));
	assert_eq!(
		(&live.now, live.unsent.len()),
		(
			&Now::Idle {
				trouble: Some(Trouble::Offline)
			},
			1
		)
	);
	assert_eq!(entries(&live), [person("Hi")]);
	trial.session.retry();
	trial.until(|live| live.now == WELL && live.unsent.is_empty());
	assert_eq!(trial.received("session/prompt").len(), 2);

	let short = Limits {
		start: Duration::from_millis(200),
		..limits()
	};
	let live = open_with("mute", |_| {}, short).until(|live| live.now != Now::Starting);
	assert!(matches!(
		live.now,
		Now::Gone {
			trouble: Some(Trouble::NotStarted { .. })
		}
	));

	let folder = tempfile::tempdir().unwrap();
	let (tell, pictures) = channel();
	let missing = Command::new(folder.path().join("nothing"));
	let _session = Session::open(missing, start(folder.path(), None), move |live| {
		tell.send(live).is_ok()
	});
	let live = pictures.recv_timeout(PATIENCE).unwrap();
	assert!(matches!(
		live.now,
		Now::Gone {
			trouble: Some(Trouble::NotStarted { .. })
		}
	));
}

#[test]
fn it_is_free_only_in_a_box() {
	let trial = open("");
	trial.say("Hi");
	let live = trial.rested();
	assert_eq!(live.mode, Mode::Free);
	let change = &trial.received("session/set_config_option")[0]["params"];
	assert_eq!(
		(&change["configId"], &change["value"]),
		(&json!("mode"), &json!("bypassPermissions"))
	);

	let trial = open_with("", |start| start.boxed = false, limits());
	trial.session.set_mode(Mode::Free);
	trial.say("Hi");
	assert_eq!(trial.rested().mode, Mode::Careful);
	assert!(trial.received("session/set_config_option").is_empty());
}

#[test]
fn what_it_does_by_itself_ends_when_it_is_quiet() {
	let trial = open("alone");
	trial.say("Start the server");
	trial.until(|live| live.now == WELL && live.conversation.entries.len() == 1);
	trial.until(|live| {
		matches!(
			live.now,
			Now::Working {
				doing: Doing::Writing,
				..
			}
		)
	});
	let live = trial.until(|live| live.now == WELL);
	assert_eq!(
		entries(&live),
		[person("Start the server"), agent("The server is up.")]
	);
}

#[test]
fn what_is_cut_goes_on_from_where_it_was() {
	let trial = open("hold");
	trial.say("Do it all");
	let live = trial.until(|live| entries(live).contains(&agent("half")));
	let quota = live.quota.unwrap();
	assert_eq!(
		quota.hours.map(|hours| hours.used),
		Some(40.),
		"it was asked"
	);
	assert_eq!(quota.week.map(|week| week.used), Some(96.), "it said so");

	trial.session.hold();
	let live = trial.until(|live| matches!(live.now, Now::Idle { .. }));
	assert!(live.unfinished);
	// What is said meanwhile waits, and nothing is sent.
	trial.say("And this");
	trial.until(|live| live.unsent.len() == 1);
	thread::sleep(Duration::from_millis(100));
	assert_eq!(trial.received("session/prompt").len(), 1);

	trial.session.go_on();
	let live = trial.until(|live| live.now == WELL && !live.unfinished && live.unsent.is_empty());
	let said = [
		person("Do it all"),
		agent("half"),
		person("And this"),
		agent("Continue from where you left off. | And this"),
	];
	let talk: Vec<_> = (entries(&live).into_iter())
		.filter(|entry| !matches!(entry, Entry::Work(_)))
		.collect();
	assert_eq!(talk, said);
}

#[test]
fn counts_how_many_times_the_same_fails() {
	let trial = open("fails");
	trial.say("Test it");
	let live = trial.until(|live| entries(live).contains(&agent("again")));
	let failing = live.failing.unwrap();
	assert_eq!((failing.what.as_str(), failing.times), ("npm test", 2));
	// What a person says is a new start, and that it goes well too.
	trial.say("Use node 24");
	let live = trial.until(|live| entries(live).contains(&agent("well")));
	assert_eq!(live.failing, None);
}
