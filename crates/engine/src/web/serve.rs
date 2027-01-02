//! The server of a task, from its start until it ends, and the browser that shows it.

use std::{
	io::{self, BufRead, BufReader, Read, Write},
	net::{SocketAddr, TcpStream},
	os::unix::process::CommandExt,
	process::{Child, Command, Stdio},
	sync::{
		Arc,
		mpsc::{Receiver, RecvTimeoutError, Sender},
	},
	thread::{self, JoinHandle},
	time::{Duration, Instant},
};

use rustix::process::{
	Pid, Signal, WaitId, WaitIdOptions, kill_process_group, test_kill_process_group, waitid,
};

use super::{Run, Served, WebStage, WebTrouble, ground::Ground, run};
use crate::{
	browser::{Browser, OpenError, Options},
	computer::Apart,
	sandbox::{Enclosure, WallError},
};

/// What the thread of a web hears.
pub(super) enum Note {
	Stop,
	Said(String),
	/// Nobody holds the output of the program any more: it ended, or works in silence.
	Silent,
	Talks(u16, Talk),
	Browser(Result<Browser, OpenError>),
}

/// How what listens on a port answers, from worse to better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Talk {
	Nothing,
	/// It waits for a greeting that is not of plain HTTP.
	Secure,
	Http,
	/// With a page.
	Page,
}

pub(super) struct Job {
	pub ground: Ground,
	pub run: Run,
	pub browser: Options,
	pub notes: Receiver<Note>,
	/// To hear from the threads of this one.
	pub tell: Sender<Note>,
	/// It has the folder of the browser until it ends.
	pub before: Option<JoinHandle<()>>,
}

/// Each time it looks for the port. It goes through every process of the computer.
const LOOK: Duration = Duration::from_millis(250);
/// What a better answer than the first has to arrive.
const BETTER: Duration = Duration::from_secs(3);
const GOODBYE: Duration = Duration::from_secs(4);
const LINES_KEPT: usize = 14;
/// More than any project has. Each is asked in a thread of its own.
const MOST_ASKED: usize = 64;

/// Turns the web on and stays with it until it ends or it is told to. `show` gives each step to who
/// looks at it, and says whether there is still someone.
pub(super) fn serve(job: Job, show: impl Fn(WebStage, Option<&Browser>) -> bool) {
	let Job {
		ground,
		run,
		browser: options,
		notes,
		tell,
		before,
	} = job;
	if let Some(before) = before {
		// One that failed has ended too.
		let _ = before.join();
	}
	let opens = thread::spawn({
		let tell = tell.clone();
		move || {
			// If nobody takes it, it closes here.
			let _ = tell.send(Note::Browser(Browser::open(options)));
		}
	});
	let mut web = Serving {
		ground: &ground,
		notes: &notes,
		tell: &tell,
		show: &show,
		program: None,
		said: Vec::new(),
		is_new: false,
		shown: Instant::now(),
		browser: None,
	};
	if let Err(End::Trouble(trouble)) = web.live(&run) {
		show(WebStage::Failed(trouble), None);
	}
	drop(web);
	ground.wall.close_unused();
	let _ = opens.join();
	// The browser can have opened when nobody waited for it.
	drop(notes);
}

enum End {
	/// It was told to, or there is nobody left.
	Told,
	Trouble(WebTrouble),
}

struct Serving<'a, S> {
	ground: &'a Ground,
	notes: &'a Receiver<Note>,
	tell: &'a Sender<Note>,
	show: &'a S,
	program: Option<Program>,
	/// The last lines.
	said: Vec<String>,
	/// The very last was not shown yet.
	is_new: bool,
	/// When one was.
	shown: Instant,
	browser: Option<Browser>,
}

impl<S: Fn(WebStage, Option<&Browser>) -> bool> Serving<'_, S> {
	fn live(&mut self, run: &Run) -> Result<(), End> {
		let found = self.ground.wall.servers();
		// The agent may have it on already, and two of the same project often can't be.
		let port = match self.best(&found, run)? {
			Some(port) => port,
			None => {
				if let Some(before) = run::before(&self.ground.folder, run) {
					self.finish(&before)?;
				}
				match self.start(run, &found, None) {
					Err(End::Trouble(WebTrouble::Ended { said })) if is_taken(&said) => {
						self.said.clear();
						self.start(run, &found, self.free_port())?
					}
					other => other?,
				}
			}
		};
		self.open(port)?;
		self.stay(port.0)
	}

	fn show(&self, stage: WebStage) -> Result<(), End> {
		if (self.show)(stage, self.browser.as_ref()) {
			Ok(())
		} else {
			Err(End::Told)
		}
	}

	fn starting(&mut self, run: &Run) -> Result<(), End> {
		self.is_new = false;
		self.shown = Instant::now();
		self.show(WebStage::Starting {
			run: run.clone(),
			said: self.said.last().cloned().unwrap_or_default(),
		})
	}

	/// Shows what it says, a few times each second: it can say thousands of lines in one.
	fn go_on(&mut self, run: &Run) -> Result<(), End> {
		if self.is_new && self.shown.elapsed() > LOOK / 2 {
			self.starting(run)?;
		}
		Ok(())
	}

	/// The next note that is not for everyone, or None when `wait` passes.
	fn hear(&mut self, wait: Duration) -> Result<Option<Note>, End> {
		match self.notes.recv_timeout(wait) {
			Ok(Note::Stop) | Err(RecvTimeoutError::Disconnected) => Err(End::Told),
			Ok(Note::Browser(Ok(browser))) => {
				self.browser = Some(browser);
				Ok(None)
			}
			Ok(Note::Browser(Err(error))) => Err(End::Trouble(WebTrouble::Browser(error))),
			Ok(Note::Said(line)) => {
				if self.said.len() == LINES_KEPT {
					self.said.remove(0);
				}
				self.said.push(line);
				self.is_new = true;
				Ok(None)
			}
			Ok(note) => Ok(Some(note)),
			Err(RecvTimeoutError::Timeout) => Ok(None),
		}
	}

	/// Starts a program of the project, with what it says coming as notes.
	fn launch(&mut self, run: &Run, port: Option<u16>) -> Result<(), End> {
		let trouble = |error: io::Error| End::Trouble(WebTrouble::Start(error.kind()));
		let given = port.or_else(|| {
			let asks = run.words.iter().any(|word| word.contains(Run::PORT));
			asks.then(|| self.free_port()).flatten()
		});
		let words: Vec<String> = run
			.words
			.iter()
			.map(|word| match given {
				Some(port) => word.replace(Run::PORT, &port.to_string()),
				None => word.clone(),
			})
			.collect();
		let (program, arguments) = words
			.split_first()
			.ok_or(End::Trouble(WebTrouble::Start(io::ErrorKind::InvalidInput)))?;
		let folder = self.folder(run).map_err(trouble)?;
		// A program of the project is found from where it starts.
		let program = if program.contains('/') && !program.starts_with('/') {
			folder.join(program)
		} else {
			program.into()
		};
		let command = self.ground.wall.command(program, arguments);
		let mut command = command.map_err(|error| {
			End::Trouble(match error {
				WallError::NoProgram(program) => {
					WebTrouble::NoProgram(program.to_string_lossy().into_owned())
				}
				other => WebTrouble::Ground(crate::Halt::Wall(other)),
			})
		})?;
		command.current_dir(&folder);
		// Not to open the browser of the person, and not to ask anything.
		command.env("BROWSER", "none").env("CI", "");
		command.env("FORCE_COLOR", "0").env("NO_COLOR", "1");
		if let Some(port) = given {
			command.env("PORT", port.to_string());
		}
		self.program = Some(Program::start(command, self.tell.clone()).map_err(trouble)?);
		Ok(())
	}

	/// Where a run starts, which can't be out of the project.
	fn folder(&self, run: &Run) -> io::Result<std::path::PathBuf> {
		let root = self.ground.folder.canonicalize()?;
		let folder = root.join(&run.folder).canonicalize()?;
		if folder.starts_with(&root) {
			Ok(folder)
		} else {
			Err(io::ErrorKind::PermissionDenied.into())
		}
	}

	fn free_port(&self) -> Option<u16> {
		let used = self.ground.wall.servers();
		let is_free = |port: &u16| !used.contains(port);
		match self.ground.wall.ports() {
			// All are of the task.
			[] => (3000..4000).find(is_free),
			kept => kept.iter().copied().find(is_free),
		}
	}

	/// Runs something until it ends well.
	fn finish(&mut self, run: &Run) -> Result<(), End> {
		self.starting(run)?;
		self.launch(run, None)?;
		loop {
			if let Some(Note::Silent) = self.hear(LOOK)? {
				break;
			}
			self.go_on(run)?;
		}
		let good = self.program.take().is_some_and(Program::end);
		let said = std::mem::take(&mut self.said);
		if good {
			Ok(())
		} else {
			Err(End::Trouble(WebTrouble::Ended { said }))
		}
	}

	/// Starts the server and waits until it listens, for as long as it takes: some compile first.
	fn start(&mut self, run: &Run, known: &[u16], port: Option<u16>) -> Result<(u16, Talk), End> {
		self.starting(run)?;
		self.launch(run, port)?;
		let mut search = Search::new(run.port, known);
		let mut silent = false;
		let mut next = Instant::now();
		loop {
			let wait = next.saturating_duration_since(Instant::now());
			match self.hear(wait)? {
				Some(Note::Silent) => silent = true,
				Some(Note::Talks(port, talk)) => search.heard(port, talk),
				_ => {}
			}
			self.go_on(run)?;
			if let Some(found) = search.best() {
				return Ok(found);
			}
			if Instant::now() < next {
				continue;
			}
			next = Instant::now() + LOOK;
			let ports = self.ground.wall.servers();
			for port in search.look(&ports) {
				ask(&self.ground.wall, port, self.tell);
			}
			// What works in silence has to be listening already, or about to.
			if silent
				&& search.asked.is_empty()
				&& self.program.as_ref().is_none_or(Program::has_ended)
			{
				self.program = None;
				let said = self.said.clone();
				return Err(End::Trouble(WebTrouble::Ended { said }));
			}
		}
	}

	/// The one of some servers that has a page.
	fn best(&mut self, ports: &[u16], run: &Run) -> Result<Option<(u16, Talk)>, End> {
		let mut search = Search::new(run.port, &[]);
		let asked = search.look(ports);
		for port in &asked {
			ask(&self.ground.wall, *port, self.tell);
		}
		let until = Instant::now() + BETTER;
		let mut waiting = asked.len();
		while waiting > 0 && Instant::now() < until {
			if let Some(Note::Talks(port, talk)) = self.hear(LOOK)? {
				waiting -= 1;
				if talk == Talk::Page && run.port.is_none_or(|known| known == port) {
					return Ok(Some((port, talk)));
				}
			}
		}
		Ok(None)
	}

	/// Takes the browser there.
	fn open(&mut self, (port, talk): (u16, Talk)) -> Result<(), End> {
		while self.browser.is_none() {
			self.hear(Duration::from_secs(60))?;
		}
		let scheme = if talk == Talk::Secure {
			"https"
		} else {
			"http"
		};
		let address = format!("{scheme}://localhost:{port}");
		if let Some(browser) = &self.browser {
			// It is an address of the web: it was just written.
			let _ = browser.page().go(&address);
		}
		// The browser of the person has what they left open in other pages, and it is not for the page of
		// people that nobody knows.
		let is_known = !self.ground.strange;
		let outside = is_known
			.then(|| self.ground.wall.reach(port).ok())
			.flatten();
		let outside = outside.map(|at| format!("{scheme}://localhost:{}", at.port()));
		self.show(WebStage::On(Served {
			address,
			outside,
			folder: self.ground.folder.clone(),
		}))
	}

	/// Until the server ends.
	fn stay(&mut self, port: u16) -> Result<(), End> {
		const LONG: Duration = Duration::from_secs(24 * 3600);
		let mut wait = if self.program.is_some() {
			LONG
		} else {
			8 * LOOK
		};
		loop {
			let note = self.hear(wait)?;
			if matches!(note, Some(Note::Silent)) {
				wait = 8 * LOOK;
			}
			if wait == LONG || note.is_some() {
				continue;
			}
			// It is of someone else or says nothing, so there is no other way to know.
			if !self.ground.wall.servers().contains(&port) {
				self.program = None;
				let said = std::mem::take(&mut self.said);
				return Err(End::Trouble(WebTrouble::Ended { said }));
			}
		}
	}
}

fn is_taken(said: &[String]) -> bool {
	said.iter().any(|line| {
		let line = line.to_lowercase();
		["eaddrinuse", "already in use", "already running on"]
			.iter()
			.any(|sign| line.contains(sign))
	})
}

/// Which of the ports that open is the one of the page.
struct Search {
	expected: Option<u16>,
	/// Not to be looked at, or already asked.
	asked: Vec<u16>,
	known: Vec<u16>,
	best: Option<(u16, Talk)>,
	since: Option<Instant>,
}

impl Search {
	fn new(expected: Option<u16>, known: &[u16]) -> Self {
		Self {
			expected,
			asked: Vec::new(),
			known: known.to_vec(),
			best: None,
			since: None,
		}
	}

	/// The new ones.
	fn look(&mut self, ports: &[u16]) -> Vec<u16> {
		// One that closed and opens again is a server that started again.
		self.asked.retain(|port| ports.contains(port));
		let is_new = |port: &&u16| !self.known.contains(port) && !self.asked.contains(port);
		let most = MOST_ASKED.saturating_sub(self.asked.len());
		let new: Vec<u16> = ports.iter().filter(is_new).copied().take(most).collect();
		self.asked.extend(&new);
		new
	}

	fn heard(&mut self, port: u16, talk: Talk) {
		if talk == Talk::Nothing {
			// It may not be ready yet.
			self.asked.retain(|asked| *asked != port);
			return;
		}
		self.since.get_or_insert_with(Instant::now);
		if self.best.is_none_or(|(_, best)| best < talk) {
			self.best = Some((port, talk));
		}
		if self.expected == Some(port) {
			self.best = Some((port, talk.max(Talk::Page)));
		}
	}

	fn best(&self) -> Option<(u16, Talk)> {
		let sure = |(_, talk): &(u16, Talk)| *talk == Talk::Page;
		let late = self.since.is_some_and(|since| since.elapsed() > BETTER);
		self.best.filter(|best| sure(best) || late)
	}
}

/// Asks for the page of a port, in a thread of its own: the first time some take long.
fn ask(wall: &Arc<Enclosure>, port: u16, tell: &Sender<Note>) {
	let (wall, tell) = (wall.clone(), tell.clone());
	thread::spawn(move || {
		let talk = wall.reach(port).map_or(Talk::Nothing, |at| talk(at, port));
		if talk == Talk::Nothing {
			thread::sleep(LOOK);
		}
		let _ = tell.send(Note::Talks(port, talk));
	});
}

fn talk(at: SocketAddr, port: u16) -> Talk {
	let ask = || -> io::Result<Vec<u8>> {
		let mut stream = TcpStream::connect_timeout(&at, Duration::from_secs(2))?;
		stream.set_write_timeout(Some(Duration::from_secs(2)))?;
		stream.set_read_timeout(Some(Duration::from_secs(40)))?;
		let ask = format!(
			"GET / HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html,*/*;q=0.8\r\nConnection: close\r\n\r\n"
		);
		stream.write_all(ask.as_bytes())?;
		let mut head = Vec::new();
		let mut part = [0; 2048];
		while head.len() < 32 * 1024 && !head.windows(4).any(|end| end == b"\r\n\r\n") {
			match stream.read(&mut part)? {
				0 => break,
				read => head.extend(&part[..read]),
			}
		}
		Ok(head)
	};
	match ask() {
		Ok(head) => read(&head),
		Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Talk::Secure,
		Err(_) => Talk::Nothing,
	}
}

fn read(head: &[u8]) -> Talk {
	/// What starts an answer that is encrypted, even to say that it did not understand.
	const ALERT: u8 = 0x15;
	if head.first().is_none_or(|first| *first == ALERT) {
		return Talk::Secure;
	}
	let mut headers = [httparse::EMPTY_HEADER; 96];
	let mut answer = httparse::Response::new(&mut headers);
	if answer.parse(head).is_err() {
		return Talk::Nothing;
	}
	let Some(code) = answer.code else {
		return Talk::Nothing;
	};
	let has = |name: &str, value: &str| {
		answer.headers.iter().any(|header| {
			let is = String::from_utf8_lossy(header.value).to_lowercase();
			header.name.eq_ignore_ascii_case(name) && is.contains(value)
		})
	};
	let moved = (300..400).contains(&code) && has("location", "");
	if moved || (has("content-type", "text/html") && code != 404) {
		Talk::Page
	} else {
		Talk::Http
	}
}

/// A program of the project and all that it starts.
struct Program {
	child: Child,
	group: Pid,
	reads: Option<JoinHandle<()>>,
}

impl Program {
	fn start(mut command: Command, tell: Sender<Note>) -> io::Result<Self> {
		let (says, hears) = io::pipe()?;
		command
			.stdin(Stdio::null())
			.stdout(hears.try_clone()?)
			.stderr(hears)
			.process_group(0);
		let child = command.apart().spawn()?;
		// The command has the other end, and the pipe would never close.
		drop(command);
		let group = Pid::from_child(&child);
		let reads = thread::spawn(move || {
			let mut lines = BufReader::new(says);
			let mut line = Vec::new();
			for count in 1_u64.. {
				// No faster than it is heard, or what waits would fill the memory.
				if count.is_multiple_of(100) {
					thread::sleep(Duration::from_millis(5));
				}
				line.clear();
				const LONGEST: u64 = 4096;
				match (&mut lines).take(LONGEST).read_until(b'\n', &mut line) {
					Ok(0) | Err(_) => break,
					Ok(_) => {}
				}
				let line = plain(&String::from_utf8_lossy(&line));
				if !line.is_empty() && tell.send(Note::Said(line)).is_err() {
					// It still has to be read, or the program would stop at a full pipe.
					let _ = io::copy(&mut lines, &mut io::sink());
					break;
				}
			}
			let _ = tell.send(Note::Silent);
		});
		Ok(Self {
			child,
			group,
			reads: Some(reads),
		})
	}

	/// It stays there as ended, so that its number is not given to another.
	fn has_ended(&self) -> bool {
		let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
		!matches!(waitid(WaitId::Pid(self.group), options), Ok(None))
	}

	/// Waits for it, and says whether it did what it had to.
	fn end(mut self) -> bool {
		self.child.wait().is_ok_and(|status| status.success())
	}
}

impl Drop for Program {
	fn drop(&mut self) {
		// Nothing is left of it if this fails.
		let _ = kill_process_group(self.group, Signal::TERM);
		let until = Instant::now() + GOODBYE;
		let is_silent =
			|reads: &Option<JoinHandle<()>>| reads.as_ref().is_none_or(JoinHandle::is_finished);
		while Instant::now() < until && !(self.has_ended() && is_silent(&self.reads)) {
			thread::sleep(Duration::from_millis(20));
		}
		let _ = kill_process_group(self.group, Signal::KILL);
		let _ = self.child.wait();
		// The others of its group end a moment later, and until then they have the port.
		let until = Instant::now() + Duration::from_secs(1);
		while Instant::now() < until && test_kill_process_group(self.group).is_ok() {
			thread::sleep(Duration::from_millis(5));
		}
		// Not waited for: what it left behind in another group ends with the wall, and not before.
		self.reads.take();
	}
}

/// A line without the colours and the moves of a terminal.
fn plain(line: &str) -> String {
	let mut plain = String::new();
	// What is drawn again over the same line.
	let line = line.trim_end();
	let mut letters = line.rsplit('\r').next().unwrap_or(line).chars();
	while let Some(letter) = letters.next() {
		if letter != '\x1b' {
			if !letter.is_control() || letter == '\t' {
				plain.push(letter);
			}
			continue;
		}
		match letters.next() {
			Some('[') => {
				letters.find(|letter| ('@'..='~').contains(letter));
			}
			Some(']') => {
				letters.find(|letter| *letter == '\x07' || *letter == '\\');
			}
			_ => {}
		}
	}
	plain.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_line_is_read_without_its_colours() {
		let line =
			"\x1b[2K\x1b[1G  \x1b[32m➜\x1b[39m  Local:\x1b]8;;http://x\x07 here\x1b]8;;\x07\r\n";
		assert_eq!(plain(line), "  ➜  Local: here");
		assert_eq!(plain("10%\r 20%\r 30%\n"), " 30%");
	}

	#[test]
	fn the_port_with_a_page_wins() {
		let page = b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n";
		assert_eq!(read(page), Talk::Page);
		assert_eq!(
			read(b"HTTP/1.1 302 Found\r\nLocation: /in\r\n\r\n"),
			Talk::Page
		);
		assert_eq!(
			read(b"HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\n\r\n"),
			Talk::Http
		);
		assert_eq!(read(b"\x15\x03\x01"), Talk::Secure);
		assert_eq!(read(b"220 mail"), Talk::Nothing);

		let mut search = Search::new(None, &[1]);
		assert_eq!(search.look(&[1, 2, 3]), [2, 3]);
		assert_eq!(search.look(&[1, 2, 3, 4]), [4]);
		search.heard(2, Talk::Http);
		assert_eq!(search.best(), None);
		search.heard(3, Talk::Page);
		assert_eq!(search.best(), Some((3, Talk::Page)));
		let all: Vec<u16> = (1..1000).collect();
		search.look(&all);
		assert_eq!(search.asked.len(), MOST_ASKED);

		let mut search = Search::new(Some(9), &[]);
		search.look(&[8, 9]);
		search.heard(9, Talk::Http);
		assert_eq!(search.best().map(|(port, _)| port), Some(9));
	}
}
