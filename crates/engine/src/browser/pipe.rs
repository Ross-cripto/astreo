//! The DevTools protocol over two pipes: nobody else in this computer can speak to the browser.

use std::{
	collections::HashMap,
	fs::File,
	io::{self, BufRead, BufReader, Write},
	os::{
		fd::{AsRawFd, FromRawFd, OwnedFd},
		unix::process::CommandExt,
	},
	process::{Child, Command, Stdio},
	sync::{
		Mutex, MutexGuard, PoisonError,
		atomic::{AtomicU64, Ordering},
		mpsc,
	},
	thread,
	time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::computer::Apart;

/// Where the browser reads what it is asked, and where it writes.
const ASKED: i32 = 3;
const TOLD: i32 = 4;

type Reply = Box<dyn FnOnce(Result<Value, CallError>) + Send>;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CallError {
	/// The browser is no more.
	Ended,
	/// It did not answer in time.
	Silent,
	/// What the browser said.
	Refused(String),
}

/// The way to ask. It never waits for the browser, except in [`Line::call`].
pub(super) struct Line {
	out: mpsc::Sender<Vec<u8>>,
	/// `None` once the browser ended.
	waiting: Mutex<Option<HashMap<u64, Reply>>>,
	next: AtomicU64,
}

pub(super) enum Heard {
	Event {
		session: String,
		method: String,
		params: Value,
	},
	/// It comes alone because it is most of what the browser says, and the longest.
	Frame {
		session: String,
		/// What to give back to get the next ones.
		number: i64,
		/// In base64.
		picture: String,
	},
}

#[derive(Deserialize)]
struct CastFrame<'a> {
	#[serde(borrow)]
	params: CastParams<'a>,
	#[serde(rename = "sessionId")]
	session: String,
}

#[derive(Deserialize)]
struct CastParams<'a> {
	data: &'a str,
	#[serde(rename = "sessionId")]
	number: i64,
}

impl Line {
	/// Of no browser.
	#[cfg(feature = "sample")]
	pub fn to_nobody() -> Self {
		Self {
			out: mpsc::channel().0,
			waiting: Mutex::new(None),
			next: AtomicU64::new(0),
		}
	}

	pub fn send(&self, session: &str, method: &str, params: Value) {
		self.ask(session, method, params, |_| {});
	}

	/// `reply` runs in the thread that hears the browser, so it can't wait for another answer.
	pub fn ask(
		&self,
		session: &str,
		method: &str,
		params: Value,
		reply: impl FnOnce(Result<Value, CallError>) + Send + 'static,
	) {
		let id = self.next.fetch_add(1, Ordering::Relaxed);
		let mut message = json!({"id": id, "method": method, "params": params});
		if !session.is_empty() {
			message["sessionId"] = session.into();
		}
		let mut line = message.to_string().into_bytes();
		trace(">", &line);
		line.push(0);
		{
			let mut waiting = lock(&self.waiting);
			if let Some(waiting) = waiting.as_mut() {
				waiting.insert(id, Box::new(reply));
				// If who writes is gone the browser is ending, and then all that waits is told.
				let _ = self.out.send(line);
				return;
			}
		}
		reply(Err(CallError::Ended));
	}

	pub fn call(
		&self,
		session: &str,
		method: &str,
		params: Value,
		wait: Duration,
	) -> Result<Value, CallError> {
		let (tell, told) = mpsc::sync_channel(1);
		self.ask(session, method, params, move |answer| {
			let _ = tell.send(answer);
		});
		told.recv_timeout(wait).unwrap_or(Err(CallError::Silent))
	}

	fn answered(&self, id: u64, answer: Result<Value, CallError>) {
		let reply = lock(&self.waiting)
			.as_mut()
			.and_then(|waiting| waiting.remove(&id));
		if let Some(reply) = reply {
			reply(answer);
		}
	}

	fn end(&self) {
		let waiting = lock(&self.waiting).take();
		for (_, reply) in waiting.into_iter().flatten() {
			reply(Err(CallError::Ended));
		}
	}
}

/// What the browser says, for the thread that listens.
pub(super) struct Ear(BufReader<File>);

impl Ear {
	/// Hears until the browser ends.
	pub fn listen(self, line: &Line, mut hear: impl FnMut(Heard)) {
		let mut input = self.0;
		let mut message = Vec::new();
		loop {
			message.clear();
			match input.read_until(0, &mut message) {
				Ok(0) | Err(_) => break,
				Ok(_) => {}
			}
			if message.last() == Some(&0) {
				message.pop();
			}
			trace("<", &message);
			if message.starts_with(br#"{"method":"Page.screencastFrame""#)
				&& let Ok(frame) = serde_json::from_slice::<CastFrame>(&message)
			{
				hear(Heard::Frame {
					session: frame.session,
					number: frame.params.number,
					picture: frame.params.data.to_owned(),
				});
				continue;
			}
			let Ok(mut value) = serde_json::from_slice::<Value>(&message) else {
				continue;
			};
			if let Some(id) = value["id"].as_u64() {
				let answer = match value.get("error") {
					Some(error) => Err(CallError::Refused(
						error["message"].as_str().unwrap_or_default().to_owned(),
					)),
					None => Ok(value["result"].take()),
				};
				line.answered(id, answer);
			} else if let Some(method) = value["method"].as_str().map(str::to_owned) {
				hear(Heard::Event {
					session: value["sessionId"].as_str().unwrap_or_default().to_owned(),
					method,
					params: value["params"].take(),
				});
			}
		}
		line.end();
	}
}

/// Starts the browser with the two pipes in the places it expects.
pub(super) fn start(mut command: Command) -> io::Result<(Child, Line, Ear)> {
	// They stay open until it has started: they hold the low numbers, so that nothing that the
	// standard library opens to start a process is where the pipes go.
	let (child_reads, we_write) = pipe()?;
	let (we_read, child_writes) = pipe()?;
	let (reads, writes) = (high(&child_reads)?, high(&child_writes)?);
	command
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.process_group(0)
		.apart();
	let (from, to) = (reads.as_raw_fd(), writes.as_raw_fd());
	#[cfg(target_os = "linux")]
	let as_before = std::env::var_os("LOOK_AS_BEFORE").is_some();
	// SAFETY: only async-signal-safe calls between fork and exec, on descriptors open until then.
	unsafe {
		command.pre_exec(move || {
			if libc::dup2(from, ASKED) == -1 || libc::dup2(to, TOLD) == -1 {
				return Err(io::Error::last_os_error());
			}
			#[cfg(target_os = "linux")]
			if !as_before {
				leave_no_memory();
			}
			Ok(())
		});
	}
	let child = command.spawn()?;
	drop((child_reads, child_writes, reads, writes));

	let (out, lines) = mpsc::channel::<Vec<u8>>();
	let mut output = File::from(we_write);
	// A browser that is busy does not read, and who asks can't wait for it.
	thread::Builder::new()
		.name("browser asks".into())
		.spawn(move || {
			while let Ok(line) = lines.recv() {
				if output.write_all(&line).is_err() {
					return;
				}
			}
		})?;
	let line = Line {
		out,
		waiting: Mutex::new(Some(HashMap::new())),
		next: AtomicU64::new(1),
	};
	let ear = Ear(BufReader::with_capacity(1 << 18, File::from(we_read)));
	Ok((child, line, ear))
}

/// When a page breaks, Linux hands the memory of its process to the program that keeps those of the
/// computer, and nobody hears of the end until it has read it all. With as much as a page reserves that
/// takes longer than anyone waits, and what the person wrote in the page would stay in a file.
#[cfg(target_os = "linux")]
fn leave_no_memory() {
	// With zero the system hands it over all the same: one is how it is told not to.
	let least = libc::rlimit {
		rlim_cur: 1,
		rlim_max: 1,
	};
	// SAFETY: it only reads a local. It fails where the limit is zero and can't be raised.
	unsafe { libc::setrlimit(libc::RLIMIT_CORE, &least) };
}

/// Whether it has ended. It still keeps its number, so nobody else can have it.
pub(super) fn has_ended(child: &Child) -> bool {
	// SAFETY: it is a plain structure of numbers, and the call only writes in it.
	unsafe {
		let mut about: libc::siginfo_t = std::mem::zeroed();
		let how = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
		let asked = libc::waitid(libc::P_PID, child.id(), &mut about, how);
		asked == -1 || about.si_pid() != 0
	}
}

/// Ends the browser and all that it started, which has to be before anybody waits for it.
pub(super) fn kill_group(child: &Child) {
	// SAFETY: a signal to the group that the browser began, whose number is its own until it is waited
	// for.
	unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
}

/// What reads and what writes, closed in any other program that is started.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
	let mut ends = [-1; 2];
	// SAFETY: the pointer is to a local that outlives the call.
	if unsafe { libc::pipe(ends.as_mut_ptr()) } == -1 {
		return Err(io::Error::last_os_error());
	}
	// SAFETY: the call just gave us these two and nobody else holds them.
	let ends = ends.map(|end| unsafe { OwnedFd::from_raw_fd(end) });
	for end in &ends {
		// SAFETY: a plain flag change on a descriptor we own.
		if unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
			return Err(io::Error::last_os_error());
		}
	}
	let [reads, writes] = ends;
	Ok((reads, writes))
}

/// The same, in a number that is not one of those the browser expects.
fn high(end: &OwnedFd) -> io::Result<OwnedFd> {
	// SAFETY: it makes a new descriptor, which only we hold.
	unsafe {
		match libc::fcntl(end.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) {
			-1 => Err(io::Error::last_os_error()),
			end => Ok(OwnedFd::from_raw_fd(end)),
		}
	}
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Temporary: what is said, for a test that fails.
fn trace(way: &str, message: &[u8]) {
	#[cfg(test)]
	{
		static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
		let at = START.get_or_init(std::time::Instant::now).elapsed();
		let text = String::from_utf8_lossy(&message[..message.len().min(420)]).into_owned();
		eprintln!("TRACE {:.3} {way} {text}", at.as_secs_f64());
	}
	let _ = (way, message);
}
