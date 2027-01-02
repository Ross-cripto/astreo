//! The tools as an agent sees them: a program of its own and lines of JSON.

use std::{
	env,
	io::{BufRead, BufReader, Write},
	os::unix::{fs::symlink, net::UnixStream},
	path::{Path, PathBuf},
	process::{Child, ChildStdin, ChildStdout, Command, Stdio},
	sync::mpsc::{Receiver, channel},
	thread,
	time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{server::Call, *};
use crate::{
	agent::person_path,
	sandbox::{Enclosure, Wall},
};

const SOCKET: &str = "ASTREO_FAKE_RELAY";

#[test]
#[ignore = "it is the program the other tests run"]
fn fake_relay() {
	let Some(socket) = env::var_os(SOCKET) else {
		return;
	};
	// The test runner leaves a line half written.
	println!();
	relay::carry(socket);
}

struct Agent {
	lines: BufReader<UnixStream>,
}

impl Agent {
	fn at(server: &Server) -> Self {
		let stream = UnixStream::connect(&server.door().arguments[1]).unwrap();
		stream
			.set_read_timeout(Some(Duration::from_secs(20)))
			.unwrap();
		Self {
			lines: BufReader::new(stream),
		}
	}

	fn say(&mut self, message: &Value) {
		writeln!(self.lines.get_mut(), "{message}").unwrap();
	}

	fn hear(&mut self) -> Value {
		let mut line = String::new();
		self.lines.read_line(&mut line).unwrap();
		serde_json::from_str(&line).unwrap()
	}

	fn call(&mut self, id: u64, tool: &str, input: Value) {
		self.say(&call(id, tool, input));
	}
}

fn call(id: u64, tool: &str, input: Value) -> Value {
	let params = json!({ "name": tool, "arguments": input });
	json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params })
}

fn tools() -> Vec<Tool> {
	let input = json!({ "type": "object" });
	let mut slow = Tool::new("slow", "Takes its time.", input.clone());
	slow.time = Duration::from_millis(150);
	vec![Tool::new("echo", "Says the same.", input), slow]
}

fn open() -> (TempDir, Server, Receiver<Call>) {
	let folder = tempfile::tempdir().unwrap();
	let (give, calls) = channel();
	let server = Server::open(folder.path(), tools(), move |call| {
		give.send(call).unwrap();
	});
	(folder, server.unwrap(), calls)
}

fn said(reply: &Value) -> (&str, bool) {
	let result = &reply["result"];
	let text = result["content"][0]["text"].as_str().unwrap();
	(text, result["isError"].as_bool().unwrap())
}

#[test]
fn an_agent_sees_the_tools_and_uses_them() {
	let (_folder, server, calls) = open();
	let mut agent = Agent::at(&server);
	agent.say(
		&json!({ "id": 1, "method": "initialize", "params": { "protocolVersion": "2099-01-01" } }),
	);
	let hello = agent.hear();
	assert_eq!(hello["result"]["protocolVersion"], "2099-01-01");
	agent.say(&json!({ "method": "notifications/initialized" }));
	agent.say(&json!({ "id": "two", "method": "tools/list" }));
	let list = agent.hear();
	assert_eq!(list["id"], "two");
	assert_eq!(list["result"]["tools"][0]["name"], "echo");
	assert_eq!(list["result"]["tools"][1]["inputSchema"]["type"], "object");

	agent.call(3, "echo", json!({ "say": "hi" }));
	let call = calls.recv().unwrap();
	assert_eq!((call.tool, &call.input), ("echo", &json!({ "say": "hi" })));
	call.answer.say(&Reply::text("hi"));
	assert_eq!(said(&agent.hear()), ("hi", false));

	agent.say(&json!({ "id": 4, "method": "resources/list" }));
	assert_eq!(agent.hear()["error"]["code"], -32601);
}

#[test]
fn what_is_not_a_tool_does_nothing() {
	let (_folder, server, calls) = open();
	let mut agent = Agent::at(&server);
	agent.call(1, "rm", json!({}));
	assert!(said(&agent.hear()).1);
	// Nor is what is not even a message, which has nobody to answer to.
	agent
		.lines
		.get_mut()
		.write_all(b"{not json}\n\n[1]\n")
		.unwrap();
	agent.say(&json!({ "id": null, "method": "tools/call", "params": { "name": "echo" } }));
	agent.say(&json!({ "id": 2, "method": "ping" }));
	assert_eq!(agent.hear()["id"], 2);
	assert!(calls.try_recv().is_err());
}

#[test]
fn nothing_is_waited_for_without_end() {
	let (_folder, server, calls) = open();
	let mut agent = Agent::at(&server);
	agent.call(1, "slow", json!({}));
	let late = calls.recv().unwrap();
	assert!(said(&agent.hear()).0.contains("too long"));
	assert!(!late.answer.is_wanted());
	late.answer.say(&Reply::text("late"));

	// One that is let go says so, and the late one said nothing.
	agent.call(2, "echo", json!({}));
	drop(calls.recv().unwrap());
	let gone = agent.hear();
	assert_eq!((&gone["id"], said(&gone).1), (&json!(2), true));

	// Of one that the agent does not want any more there is nothing to say.
	agent.call(3, "echo", json!({}));
	let call = calls.recv().unwrap();
	agent.say(&json!({ "method": "notifications/cancelled", "params": { "requestId": 3 } }));
	agent.say(&json!({ "id": 4, "method": "ping" }));
	assert_eq!(agent.hear()["id"], 4);
	call.answer.say(&Reply::text("nobody"));
	agent.say(&json!({ "id": 5, "method": "ping" }));
	assert_eq!(agent.hear()["id"], 5);
}

#[test]
fn there_is_an_end_to_how_much_it_says_and_hears() {
	let (_folder, server, calls) = open();
	let mut agent = Agent::at(&server);
	for id in 0..17 {
		agent.call(id, "echo", json!({}));
	}
	let more = agent.hear();
	assert_eq!((&more["id"], said(&more).1), (&json!(16), true));
	for call in calls.iter().take(16) {
		thread::spawn(move || call.answer.say(&Reply::text("é".repeat(60_000))));
		assert!(agent.hear().to_string().len() < 50_000);
	}

	let long = vec![b'a'; 2 * 1024 * 1024];
	_ = agent.lines.get_mut().write_all(&long);
	let mut line = String::new();
	assert_eq!(agent.lines.read_line(&mut line).unwrap_or_default(), 0);
}

#[test]
fn it_ends_even_if_its_socket_was_taken_away() {
	let (folder, server, calls) = open();
	let mut agent = Agent::at(&server);
	let socket = folder.path().join("tools");
	std::fs::remove_file(&socket).unwrap();
	symlink("/nowhere", &socket).unwrap();
	drop(server);
	let mut line = String::new();
	assert_eq!(agent.lines.read_line(&mut line).unwrap_or_default(), 0);
	// Nobody holds what answers any more.
	assert!(calls.recv_timeout(Duration::from_secs(20)).is_err());
	assert!(matches!(
		calls.try_recv(),
		Err(std::sync::mpsc::TryRecvError::Disconnected)
	));
}

// Inside the box.

struct Boxed {
	_child: Child,
	to: ChildStdin,
	from: BufReader<ChildStdout>,
}

struct Scene {
	folder: TempDir,
}

impl Scene {
	fn new() -> Self {
		let folder = tempfile::tempdir().unwrap();
		for name in ["copy", "private"] {
			std::fs::create_dir(folder.path().join(name)).unwrap();
		}
		Self { folder }
	}

	fn raise(&self) -> Enclosure {
		let place = |name| self.folder.path().join(name);
		let mut wall = Wall::new(place("copy"), place("private"));
		wall.readable = vec![Door::program().unwrap()];
		wall.path = person_path();
		Enclosure::raise(wall).unwrap()
	}
}

/// What an agent in the box starts to reach a socket.
fn start(wall: &Enclosure, socket: &Path) -> Boxed {
	let arguments = [
		"--exact",
		"tools::tests::fake_relay",
		"--ignored",
		"--nocapture",
	];
	let mut command: Command = wall.command(Door::program().unwrap(), arguments).unwrap();
	let mut child = command
		.env(SOCKET, socket)
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::null())
		.spawn()
		.unwrap();
	Boxed {
		to: child.stdin.take().unwrap(),
		from: BufReader::new(child.stdout.take().unwrap()),
		_child: child,
	}
}

impl Boxed {
	/// What comes back of a ping, if anything does.
	fn ping(&mut self) -> Option<Value> {
		_ = writeln!(self.to, "{}", json!({ "id": 7, "method": "ping" }));
		let mut line = String::new();
		while self.from.read_line(&mut line).unwrap() > 0 {
			if let Ok(answer) = serde_json::from_str(&line) {
				return Some(answer);
			}
			line.clear();
		}
		None
	}
}

#[test]
fn an_agent_reaches_its_tools_from_its_box_and_not_those_of_another() {
	let (one, other) = (Scene::new(), Scene::new());
	let (one, other) = (one.raise(), other.raise());
	let open = |wall: &Enclosure| Server::open(wall.temporary(), tools(), |_| {}).unwrap();
	let (_ones, others) = (open(&one), open(&other));
	let own: PathBuf = one.temporary().join("tools");
	assert_eq!(start(&one, &own).ping().unwrap()["id"], 7);

	let of_other = PathBuf::from(&others.door().arguments[1]);
	assert_eq!(start(&other, &of_other).ping().unwrap()["id"], 7);
	assert_eq!(start(&one, &of_other).ping(), None);
}
