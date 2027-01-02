use std::{
	io::{self, BufRead, BufReader, Read, Write},
	process::{Child, ChildStdin, Command, Stdio},
	sync::{
		Arc, Mutex, PoisonError,
		mpsc::{Receiver, Sender, channel},
	},
	thread,
	time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use serde::Serialize;
use serde_json::{Value, json};

use crate::computer::Apart;

/// What the agent sends.
#[derive(Debug)]
pub(super) enum Heard {
	Reply {
		id: i64,
		result: Result<Value, Failure>,
	},
	Request {
		id: Value,
		method: String,
		params: Value,
	},
	Note {
		method: String,
		params: Value,
	},
	/// It will send nothing else.
	End,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Failure {
	pub code: i64,
	pub message: String,
	pub data: Value,
}

/// A program that speaks JSON-RPC, one message per line, through its standard input and output.
pub(super) struct Link {
	child: Option<Child>,
	out: Option<Sender<String>>,
	complaints: Arc<Mutex<String>>,
	next: i64,
}

/// A line longer than this is not a message, and reading it whole would take the memory of the app.
const LONGEST: u64 = 64 * 1024 * 1024;

impl Link {
	pub fn open(
		command: &mut Command,
		hear: impl Fn(Heard) -> bool + Send + 'static,
	) -> io::Result<Self> {
		use std::os::unix::process::CommandExt;

		let mut child = command
			.stdin(Stdio::piped())
			.stdout(Stdio::piped())
			.stderr(Stdio::piped())
			// A group of its own, to be able to stop everything it starts.
			.process_group(0)
			.apart()
			.spawn()?;
		let (out, lines) = channel();
		let complaints = Arc::new(Mutex::new(String::new()));
		if let Some(pipe) = child.stdin.take() {
			thread::spawn(move || write(pipe, lines));
		}
		if let Some(pipe) = child.stdout.take() {
			thread::spawn(move || read(pipe, hear));
		}
		if let Some(pipe) = child.stderr.take() {
			let complaints = complaints.clone();
			thread::spawn(move || keep_last_line(pipe, &complaints));
		}
		Ok(Self {
			child: Some(child),
			out: Some(out),
			complaints,
			next: 0,
		})
	}

	pub fn ask(&mut self, method: &str, params: &impl Serialize) -> i64 {
		self.next += 1;
		self.send(json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params }));
		self.next
	}

	pub fn tell(&self, method: &str, params: &impl Serialize) {
		self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
	}

	pub fn reply(&self, id: &Value, result: &impl Serialize) {
		self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
	}

	pub fn refuse(&self, id: &Value, code: i64, message: &str) {
		let error = json!({ "code": code, "message": message });
		self.send(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
	}

	/// A program that is gone cannot be told anything: [`Heard::End`] says so on its own.
	fn send(&self, message: Value) {
		if let Some(out) = &self.out {
			_ = out.send(message.to_string());
		}
	}

	/// The last thing it wrote outside the protocol, which is where a program says why it fails.
	pub fn last_complaint(&self) -> String {
		self.complaints
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.clone()
	}

	/// Whether it ended, even when something it left behind keeps its output open.
	pub fn ended(&self) -> bool {
		self.child.as_ref().is_none_or(ended)
	}

	/// Lets it end on its own for a while and then makes it. It does not wait: a thread does.
	pub fn close(mut self, patience: Duration) {
		self.end(patience);
	}

	fn end(&mut self, patience: Duration) {
		// Without its input, an agent that works well ends.
		self.out = None;
		if let Some(mut child) = self.child.take() {
			thread::spawn(move || {
				let group = Pid::from_child(&child);
				if !ends_within(&child, patience) {
					_ = kill_process_group(group, Signal::TERM);
					ends_within(&child, Duration::from_secs(1));
				}
				// Also when it ended by itself: what it started can outlive it. The group cannot be of
				// someone else yet, because nobody has waited for the child.
				_ = kill_process_group(group, Signal::KILL);
				_ = child.wait();
			});
		}
	}
}

impl Drop for Link {
	fn drop(&mut self) {
		self.end(Duration::ZERO);
	}
}

/// Without taking its place away, so that its number is still its own.
fn ended(child: &Child) -> bool {
	let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
	!matches!(
		waitid(WaitId::Pid(Pid::from_child(child)), options),
		Ok(None)
	)
}

fn ends_within(child: &Child, patience: Duration) -> bool {
	let end = Instant::now() + patience;
	loop {
		if ended(child) {
			return true;
		}
		if Instant::now() >= end {
			return false;
		}
		thread::sleep(Duration::from_millis(10));
	}
}

fn write(mut pipe: ChildStdin, lines: Receiver<String>) {
	for mut line in lines {
		line.push('\n');
		if pipe
			.write_all(line.as_bytes())
			.and_then(|()| pipe.flush())
			.is_err()
		{
			return;
		}
	}
}

fn read(pipe: impl Read, hear: impl Fn(Heard) -> bool) {
	let mut pipe = BufReader::new(pipe);
	let mut line = Vec::new();
	loop {
		line.clear();
		match pipe.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
			Ok(0) | Err(_) => break,
			Ok(_) if !line.ends_with(b"\n") && line.len() as u64 == LONGEST => break,
			Ok(_) => {}
		}
		if let Some(heard) = understand(&line)
			&& !hear(heard)
		{
			return;
		}
	}
	hear(Heard::End);
}

/// What is not a message (a line a hook printed, a warning) is not for us.
fn understand(line: &[u8]) -> Option<Heard> {
	let Value::Object(mut message) = serde_json::from_slice(line).ok()? else {
		return None;
	};
	let id = message.remove("id");
	if let Some(Value::String(method)) = message.remove("method") {
		let params = message.remove("params").unwrap_or_default();
		return Some(match id {
			Some(id) if !id.is_null() => Heard::Request { id, method, params },
			_ => Heard::Note { method, params },
		});
	}
	let id = id?.as_i64()?;
	let result = match message.remove("error") {
		Some(error) if !error.is_null() => Err(Failure {
			code: error["code"].as_i64().unwrap_or_default(),
			message: error["message"].as_str().unwrap_or_default().into(),
			data: error["data"].clone(),
		}),
		_ => Ok(message.remove("result").unwrap_or_default()),
	};
	Some(Heard::Reply { id, result })
}

fn keep_last_line(pipe: impl Read, last: &Mutex<String>) {
	let mut pipe = BufReader::new(pipe);
	let mut line = Vec::new();
	loop {
		line.clear();
		match pipe.by_ref().take(64 * 1024).read_until(b'\n', &mut line) {
			Ok(0) | Err(_) => return,
			Ok(_) => {}
		}
		let text = String::from_utf8_lossy(&line);
		let text = text.trim();
		if !text.is_empty() {
			*last.lock().unwrap_or_else(PoisonError::into_inner) = text.chars().take(500).collect();
		}
	}
}
