use std::{
	fmt, fs,
	io::{self, Read, Write},
	net::Shutdown,
	os::unix::net::{UnixListener, UnixStream},
	path::{Path, PathBuf},
	sync::{
		Arc, Mutex, MutexGuard, PoisonError,
		atomic::{AtomicBool, AtomicU64, Ordering},
	},
	thread,
	time::{Duration, Instant},
};

use polling::{Event, Events, Poller};
use serde_json::Value;

use super::{
	Door, Reply, Tool, fits,
	wire::{self, Heard},
};

/// The tools of one agent, open for as long as this lives.
pub struct Server {
	shared: Arc<Shared>,
	socket: PathBuf,
	door: Door,
}

/// Something that was asked for. It is in the thread of who asks, so whoever gets it takes it
/// somewhere else if it can take long.
pub struct Call {
	pub tool: &'static str,
	pub input: Value,
	pub answer: Answer,
}

/// The way to answer, once. Letting it go without a word says that it was not done.
pub struct Answer {
	line: Arc<Line>,
	number: u64,
}

struct Shared {
	tools: Vec<Tool>,
	take: Box<dyn Fn(Call) + Send + Sync>,
	/// Says that somebody comes, or that it is over. The agent can take the socket away from its
	/// folder, so what comes through there is not enough to know.
	comes: Poller,
	closed: AtomicBool,
	lines: Mutex<Vec<Arc<Line>>>,
}

/// One program that is speaking.
struct Line {
	stream: UnixStream,
	writes: Mutex<()>,
	waiting: Mutex<Vec<Waiting>>,
	count: AtomicU64,
}

struct Waiting {
	number: u64,
	id: Value,
	until: Instant,
}

/// What a tool takes is never this long.
const LONGEST: usize = 1024 * 1024;
/// At the same time, of one agent.
const CALLS: usize = 16;
/// An agent has one, and sometimes another while it changes of session.
const LINES: usize = 4;
/// For an agent that has stopped reading.
const WRITE: Duration = Duration::from_secs(10);

impl Server {
	/// `folder` is one that only the box of this agent has, and goes with it: the
	/// [`temporary`](crate::sandbox::Enclosure::temporary) one. `take` can be called from several
	/// threads at once.
	pub fn open(
		folder: &Path,
		tools: Vec<Tool>,
		take: impl Fn(Call) + Send + Sync + 'static,
	) -> io::Result<Self> {
		if !fits(folder) {
			return Err(io::ErrorKind::InvalidFilename.into());
		}
		let socket = folder.join("tools");
		_ = fs::remove_file(&socket);
		let listener = UnixListener::bind(&socket)?;
		listener.set_nonblocking(true)?;
		let shared = Arc::new(Shared {
			tools,
			take: Box::new(take),
			comes: Poller::new()?,
			closed: AtomicBool::new(false),
			lines: Mutex::default(),
		});
		let server = Self {
			door: Door::to(&socket)?,
			shared: shared.clone(),
			socket,
		};
		thread::Builder::new()
			.name("tools".into())
			.spawn(move || shared.listen(&listener))?;
		Ok(server)
	}

	pub fn door(&self) -> Door {
		self.door.clone()
	}
}

impl fmt::Debug for Server {
	fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
		to.write_str("Server")
	}
}

impl Drop for Server {
	fn drop(&mut self) {
		self.shared.closed.store(true, Ordering::SeqCst);
		_ = self.shared.comes.notify();
		_ = fs::remove_file(&self.socket);
		for line in lock(&self.shared.lines).drain(..) {
			line.close();
		}
	}
}

impl Shared {
	fn listen(self: Arc<Self>, listener: &UnixListener) {
		// SAFETY: it is taken away below, before the listener is closed.
		if unsafe { self.comes.add(listener, Event::readable(0)) }.is_err() {
			return;
		}
		let mut events = Events::new();
		while !self.closed.load(Ordering::SeqCst) {
			match listener.accept() {
				Ok((stream, _)) => self.welcome(stream),
				Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
					events.clear();
					let again = self.comes.modify(listener, Event::readable(0));
					if again
						.and_then(|()| self.comes.wait(&mut events, None))
						.is_err()
					{
						break;
					}
				}
				// There are no more files to open, and there may be in a while.
				Err(_) => thread::sleep(Duration::from_millis(50)),
			}
		}
		_ = self.comes.delete(listener);
	}

	fn welcome(self: &Arc<Self>, stream: UnixStream) {
		let line = Arc::new(Line {
			stream,
			writes: Mutex::default(),
			waiting: Mutex::default(),
			count: AtomicU64::default(),
		});
		let mut lines = lock(&self.lines);
		// It can have been closed since somebody came.
		if lines.len() >= LINES || self.closed.load(Ordering::SeqCst) {
			return;
		}
		lines.push(line.clone());
		drop(lines);
		let (shared, one) = (self.clone(), line.clone());
		let started = thread::Builder::new()
			.name("tools of one".into())
			.spawn(move || shared.hear(&one));
		if started.is_err() {
			self.forget(&line);
		}
	}

	fn forget(&self, line: &Arc<Line>) {
		line.close();
		// Nobody is there to hear it, so whoever does it can stop.
		lock(&line.waiting).clear();
		lock(&self.lines).retain(|other| !Arc::ptr_eq(other, line));
	}

	fn hear(&self, line: &Arc<Line>) {
		// On macOS the one that comes from a listener that does not wait does not wait either.
		_ = line.stream.set_nonblocking(false);
		_ = line.stream.set_write_timeout(Some(WRITE));
		let mut read = Vec::new();
		while line.read(&mut read) {
			while let Some(end) = read.iter().position(|byte| *byte == b'\n') {
				let said: Vec<u8> = read.drain(..=end).collect();
				if let Some(heard) = Heard::read(&said) {
					self.answer(line, heard);
				}
			}
			if read.len() > LONGEST {
				break;
			}
		}
		self.forget(line);
	}

	fn answer(&self, line: &Arc<Line>, heard: Heard) {
		match heard {
			Heard::Hello { id, version } => line.write(&wire::hello(&id, &version)),
			Heard::List { id } => line.write(&wire::list(&id, &self.tools)),
			Heard::Ping { id } => line.write(&wire::pong(&id)),
			Heard::Unknown { id } => line.write(&wire::refusal(&id)),
			Heard::Cancel { id } => lock(&line.waiting).retain(|waiting| waiting.id != id),
			Heard::Nothing => {}
			Heard::Call { id, tool, input } => {
				let Some(tool) = self.tools.iter().find(|known| known.name == tool) else {
					let reply = Reply::failed("There is no tool with that name.");
					return line.write(&wire::reply(&id, &reply));
				};
				let Some(answer) = line.wait(id.clone(), tool.time) else {
					let reply = Reply::failed("Too many things at once. Wait for the others.");
					return line.write(&wire::reply(&id, &reply));
				};
				(self.take)(Call {
					tool: tool.name,
					input,
					answer,
				});
			}
		}
	}
}

impl Line {
	/// More of what it says. False when there will not be any.
	fn read(&self, to: &mut Vec<u8>) -> bool {
		let mut piece = [0; 16 * 1024];
		loop {
			let first = lock(&self.waiting).iter().map(|it| it.until).min();
			let left = first.map(|until| until.saturating_duration_since(Instant::now()));
			if left.is_some_and(|left| left.is_zero()) {
				self.give_up();
				continue;
			}
			// An answer that comes before then only leaves a look at the clock for nothing.
			// It only fails when the other side is gone, and then there is nothing to wait for.
			_ = self.stream.set_read_timeout(left);
			return match (&self.stream).read(&mut piece) {
				Ok(0) => false,
				Ok(read) => {
					to.extend_from_slice(&piece[..read]);
					true
				}
				Err(error) => match error.kind() {
					io::ErrorKind::Interrupted
					| io::ErrorKind::WouldBlock
					| io::ErrorKind::TimedOut => continue,
					_ => false,
				},
			};
		}
	}

	fn wait(self: &Arc<Self>, id: Value, time: Duration) -> Option<Answer> {
		let mut waiting = lock(&self.waiting);
		if waiting.len() >= CALLS || waiting.iter().any(|other| other.id == id) {
			return None;
		}
		let number = self.count.fetch_add(1, Ordering::Relaxed);
		waiting.push(Waiting {
			number,
			id,
			until: Instant::now() + time,
		});
		Some(Answer {
			line: self.clone(),
			number,
		})
	}

	fn give_up(&self) {
		let now = Instant::now();
		let late: Vec<_> = {
			let mut waiting = lock(&self.waiting);
			waiting.extract_if(.., |it| it.until <= now).collect()
		};
		let reply = Reply::failed("It took too long and it is not known whether it was done.");
		for waiting in late {
			self.write(&wire::reply(&waiting.id, &reply));
		}
	}

	fn write(&self, line: &[u8]) {
		let whole = lock(&self.writes);
		let written = (&self.stream).write_all(line);
		drop(whole);
		if written.is_err() {
			self.close();
		}
	}

	fn close(&self) {
		_ = self.stream.shutdown(Shutdown::Both);
	}
}

impl fmt::Debug for Answer {
	fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
		to.write_str("Answer")
	}
}

impl Answer {
	pub fn say(self, reply: &Reply) {
		self.give(reply);
	}

	/// The same, for who can't wait for an agent that has stopped reading.
	pub fn say_apart(self, reply: Reply) {
		thread::spawn(move || self.give(&reply));
	}

	/// Whether somebody still waits for it.
	pub fn is_wanted(&self) -> bool {
		lock(&self.line.waiting)
			.iter()
			.any(|waiting| waiting.number == self.number)
	}

	fn give(&self, reply: &Reply) {
		let mut waiting = lock(&self.line.waiting);
		let at = waiting.iter().position(|it| it.number == self.number);
		let id = at.map(|at| waiting.remove(at).id);
		drop(waiting);
		if let Some(id) = id {
			self.line.write(&wire::reply(&id, reply));
		}
	}
}

impl Drop for Answer {
	fn drop(&mut self) {
		self.give(&Reply::failed("It could not be done."));
	}
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
