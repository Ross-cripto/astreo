//! The thread of one terminal: it alone touches the grid and the pseudo-terminal.

use std::{
	collections::HashMap,
	fs::File,
	io::{ErrorKind, Read, Write},
	process::{Child, Command},
	sync::{Arc, mpsc},
	thread,
	time::{Duration, Instant},
};

use alacritty_terminal::{
	Term,
	event::{Event, EventListener, WindowSize},
	grid::{Dimensions, Scroll},
	index::{Column, Line, Point, Side},
	selection::{Selection, SelectionType},
	term::{Config, Osc52, TermMode},
	vte::ansi::{Processor, Rgb},
};
use polling::{Events, PollMode, Poller};

use crate::clients::Viewer;

use super::{
	Act, Exit, Key, Mouse, MouseAction, Place, Screen, Select, SelectBy, Size, StartError,
	Terminal, Wheel,
	bounds::{Bounded, TITLE},
	input, pty, screen,
};

const FRAME: Duration = Duration::from_micros(16_667);
const SCROLLBACK: usize = 10_000;
/// Read at once before looking at what the person did.
const CHUNK: usize = 64 * 1024;
/// Answers to the program's questions are dropped past this, so a flood of questions it never
/// reads the answers of can't grow without end.
const REPLIES: usize = 64 * 1024;
/// What the parser keeps of a string that the program doesn't end.
const UNENDED: usize = 16 * 1024 * 1024;
const PTY: usize = 0;

pub(super) enum Message {
	Act(Viewer, Act),
	Watch(async_channel::Sender<Arc<Screen>>),
	SelectedText(mpsc::Sender<Option<String>>),
	LastText(usize, mpsc::Sender<Option<(Instant, String)>>),
	Exited(Option<Exit>),
	Close,
}

struct Listener(mpsc::Sender<Event>);

impl EventListener for Listener {
	fn send_event(&self, event: Event) {
		// The receiver lives as long as the terminal that sends.
		self.0.send(event).ok();
	}
}

struct Grid(Size);

impl Dimensions for Grid {
	fn total_lines(&self) -> usize {
		self.screen_lines()
	}

	fn screen_lines(&self) -> usize {
		self.0.rows as usize
	}

	fn columns(&self) -> usize {
		self.0.columns as usize
	}
}

fn sane(size: Size) -> Size {
	Size {
		columns: size.columns.clamp(2, 1000),
		rows: size.rows.clamp(1, 500),
		..size
	}
}

pub(super) fn start(
	command: Command,
	size: Size,
) -> Result<(Terminal, async_channel::Receiver<Arc<Screen>>), StartError> {
	let size = sane(size);
	let poller = Arc::new(Poller::new().map_err(StartError::Terminal)?);
	let (master, child) = pty::spawn(command, size)?;
	let process = child.id();
	let (messages, inbox) = mpsc::channel();
	let (screens, receiver) = async_channel::bounded(1);
	let (events, asked) = mpsc::channel();
	let config = Config {
		scrolling_history: SCROLLBACK,
		// Nothing a program prints may read or write the person's clipboard.
		osc52: Osc52::Disabled,
		..Default::default()
	};
	let worker = Worker {
		term: Term::new(config, &Grid(size), Listener(events)),
		parser: Processor::new(),
		master,
		child,
		poller: poller.clone(),
		inbox,
		asked,
		screens: vec![screens],
		size,
		sizes: HashMap::new(),
		pending: Vec::new(),
		title: None,
		exit: None,
		colors: None,
		last: None,
		dirty: true,
		heard: None,
		unended: 0,
		open: true,
		writable: false,
		pointer: None,
	};
	let waker = (messages.clone(), poller.clone());
	let spawned = thread::Builder::new()
		.name("terminal".into())
		.spawn(move || worker.run())
		.and_then(|_| {
			thread::Builder::new()
				.name("terminal-wait".into())
				.spawn(move || {
					let (messages, poller) = waker;
					if messages.send(Message::Exited(pty::wait(process))).is_ok() {
						poller.notify().ok();
					}
				})
		});
	let terminal = Terminal::here(messages, poller, process);
	match spawned {
		Ok(_) => Ok((terminal, receiver)),
		// Dropping the terminal ends what did start.
		Err(error) => Err(StartError::Terminal(error)),
	}
}

struct Worker {
	term: Term<Listener>,
	parser: Processor,
	master: File,
	child: Child,
	poller: Arc<Poller>,
	inbox: mpsc::Receiver<Message>,
	asked: mpsc::Receiver<Event>,
	/// One for each who looks.
	screens: Vec<async_channel::Sender<Arc<Screen>>>,
	size: Size,
	/// What each who looks has room for.
	sizes: HashMap<Viewer, Size>,
	/// Bytes on their way to the program.
	pending: Vec<u8>,
	title: Option<Arc<str>>,
	exit: Option<Exit>,
	colors: Option<([u8; 3], [u8; 3])>,
	last: Option<Arc<Screen>>,
	dirty: bool,
	/// When the program last wrote.
	heard: Option<Instant>,
	/// The bytes since the last that could end a string.
	unended: usize,
	/// Somebody still holds the other side of the pseudo-terminal.
	open: bool,
	writable: bool,
	/// The cell the program was last told the pointer is on.
	pointer: Option<(u16, u16)>,
}

impl Worker {
	fn run(mut self) {
		let interest = polling::Event::readable(PTY);
		// SAFETY: `master` is removed from the poller before it is closed.
		if unsafe {
			self.poller
				.add_with_mode(&self.master, interest, PollMode::Level)
		}
		.is_err()
		{
			self.open = false;
		}
		let mut events = Events::new();
		let mut buffer = vec![0; CHUNK];
		let mut next_frame = Instant::now();
		loop {
			let sync = self.parser.sync_timeout().sync_timeout();
			let frame = (self.dirty && sync.is_none()).then_some(next_frame);
			let deadline = [sync, frame].into_iter().flatten().min();
			let timeout = deadline.map(|at| at.saturating_duration_since(Instant::now()));
			events.clear();
			if let Err(error) = self.poller.wait(&mut events, timeout)
				&& error.kind() != ErrorKind::Interrupted
			{
				break;
			}
			if !self.messages(&mut buffer) {
				break;
			}
			if events
				.iter()
				.any(|event| event.key == PTY && event.readable)
			{
				self.read(&mut buffer);
			}
			if self
				.parser
				.sync_timeout()
				.sync_timeout()
				.is_some_and(|at| at <= Instant::now())
			{
				self.parser.stop_sync(&mut Bounded(&mut self.term));
				self.dirty = true;
			}
			self.answer();
			self.write();
			let now = Instant::now();
			if self.dirty
				&& self.parser.sync_timeout().sync_timeout().is_none()
				&& now >= next_frame
			{
				self.publish();
				next_frame = now + FRAME;
			}
		}
		self.close();
	}

	fn messages(&mut self, buffer: &mut [u8]) -> bool {
		loop {
			let message = match self.inbox.try_recv() {
				Ok(message) => message,
				Err(mpsc::TryRecvError::Empty) => return true,
				Err(mpsc::TryRecvError::Disconnected) => return false,
			};
			match message {
				Message::Act(viewer, act) => self.act(viewer, act),
				Message::Watch(screens) => {
					if let Some(last) = &self.last {
						screens.force_send(last.clone()).ok();
					}
					self.screens.push(screens);
				}
				Message::SelectedText(reply) => {
					reply.send(self.term.selection_to_string()).ok();
				}
				Message::LastText(lines, reply) => {
					reply.send(self.last_text(lines)).ok();
				}
				Message::Exited(exit) => {
					// What it printed last is still on its way; a program it left behind may keep
					// printing, so not for ever.
					for _ in 0..256 {
						if !self.read(buffer) {
							break;
						}
					}
					self.parser.stop_sync(&mut Bounded(&mut self.term));
					self.exit = exit;
					self.dirty = true;
				}
				Message::Close => return false,
			}
		}
	}

	fn act(&mut self, viewer: Viewer, act: Act) {
		let mode = *self.term.mode();
		if matches!(act, Act::Key(_) | Act::Text(_) | Act::Paste(_))
			&& let Some(size) = self.sizes.get(&viewer)
		{
			self.resize(*size);
		}
		match act {
			Act::Key(key) => self.key(key),
			Act::Text(text) => self.typed(text.into_bytes()),
			Act::Paste(text) => self.typed(input::paste(&text, mode)),
			Act::Mouse(mouse) => self.mouse(mouse),
			Act::Wheel(wheel) => self.wheel(wheel),
			Act::Select(select) => self.select(select),
			Act::Resize(size) => {
				let size = sane(size);
				self.sizes.insert(viewer, size);
				self.resize(size);
			}
			Act::Focus(focused) => {
				self.term.is_focused = focused;
				if mode.contains(TermMode::FOCUS_IN_OUT) {
					let report: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
					self.pending.extend_from_slice(report);
				}
			}
			Act::Colors(foreground, background) => {
				self.colors = Some((foreground, background));
			}
		}
	}

	fn resize(&mut self, size: Size) {
		if size != self.size {
			self.size = size;
			pty::resize(&self.master, size);
			self.term.resize(Grid(size));
			self.dirty = true;
		}
	}

	fn typed(&mut self, bytes: Vec<u8>) {
		if bytes.is_empty() || self.exit.is_some() {
			return;
		}
		if self.term.selection.take().is_some() || self.term.grid().display_offset() != 0 {
			self.term.scroll_display(Scroll::Bottom);
			self.dirty = true;
		}
		self.pending.extend_from_slice(&bytes);
	}

	fn key(&mut self, key: Key) {
		let mode = *self.term.mode();
		if key.shift && !key.control && !key.alt && !mode.contains(TermMode::ALT_SCREEN) {
			let scroll = match key.name.as_str() {
				"pageup" => Some(Scroll::PageUp),
				"pagedown" => Some(Scroll::PageDown),
				"home" => Some(Scroll::Top),
				"end" => Some(Scroll::Bottom),
				_ => None,
			};
			if let Some(scroll) = scroll {
				self.term.scroll_display(scroll);
				self.dirty = true;
				return;
			}
		}
		if let Some(bytes) = input::key(&key, mode) {
			self.typed(bytes);
		}
	}

	fn mouse(&mut self, mouse: Mouse) {
		let cell = (mouse.column, mouse.row);
		if mouse.action == MouseAction::Move && self.pointer == Some(cell) {
			return;
		}
		self.pointer = Some(cell);
		if let Some(bytes) = input::mouse(mouse, *self.term.mode()) {
			self.pending.extend_from_slice(&bytes);
		}
	}

	fn wheel(&mut self, wheel: Wheel) {
		let mode = *self.term.mode();
		let steps = wheel.lines.unsigned_abs().min(self.size.rows as u32);
		if steps == 0 {
			return;
		}
		if mode.intersects(TermMode::MOUSE_MODE) && !wheel.shift {
			for _ in 0..steps {
				self.pending.extend_from_slice(&input::wheel(wheel, mode));
			}
		} else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !wheel.shift {
			// A pager has no history of ours: the wheel moves it with the arrows.
			let name = if wheel.lines > 0 { "up" } else { "down" };
			let arrow = Key {
				name: name.into(),
				..Default::default()
			};
			if let Some(bytes) = input::key(&arrow, mode) {
				for _ in 0..steps {
					self.pending.extend_from_slice(&bytes);
				}
			}
		} else {
			self.term.scroll_display(Scroll::Delta(wheel.lines));
			self.dirty = true;
		}
	}

	fn select(&mut self, select: Select) {
		self.dirty = true;
		match select {
			Select::Start(place, by) => {
				let (point, side) = self.point(place);
				let kind = match by {
					SelectBy::Cell => SelectionType::Simple,
					SelectBy::Word => SelectionType::Semantic,
					SelectBy::Line => SelectionType::Lines,
					SelectBy::Block => SelectionType::Block,
				};
				self.term.selection = Some(Selection::new(kind, point, side));
			}
			Select::Extend(place) => {
				if place.row < 0 {
					self.term.scroll_display(Scroll::Delta(1));
				} else if place.row >= self.size.rows as i32 {
					self.term.scroll_display(Scroll::Delta(-1));
				}
				let (point, side) = self.point(place);
				if let Some(selection) = &mut self.term.selection {
					selection.update(point, side);
				}
			}
			Select::Clear => self.term.selection = None,
		}
	}

	fn point(&self, place: Place) -> (Point, Side) {
		let row = place.row.clamp(0, self.size.rows as i32 - 1);
		let column = place.column.min(self.size.columns - 1);
		let line = Line(row - self.term.grid().display_offset() as i32);
		let side = if place.right_half {
			Side::Right
		} else {
			Side::Left
		};
		(Point::new(line, Column(column as usize)), side)
	}

	/// Reads one chunk; says whether there may be more.
	fn read(&mut self, buffer: &mut [u8]) -> bool {
		if !self.open {
			return false;
		}
		match self.master.read(buffer) {
			Ok(0) => self.hung_up(),
			Ok(read) => {
				self.advance(&buffer[..read]);
				self.dirty = true;
				self.heard = Some(Instant::now());
				self.answer();
				return true;
			}
			Err(error) if matches!(error.kind(), ErrorKind::WouldBlock) => {}
			Err(error) if error.kind() == ErrorKind::Interrupted => return true,
			// Linux says so, with an error, when nobody holds the other side.
			Err(_) => self.hung_up(),
		}
		false
	}

	fn advance(&mut self, bytes: &[u8]) {
		const CANCEL: u8 = 0x18;
		let term = &mut Bounded(&mut self.term);
		self.parser.advance(term, bytes);
		self.unended = match memchr::memrchr3(0x07, CANCEL, 0x1b, bytes) {
			Some(last) => bytes.len() - last,
			None => self.unended + bytes.len(),
		};
		if self.unended > UNENDED {
			self.parser.advance(term, &[CANCEL]);
			self.unended = 0;
		}
	}

	fn last_text(&self, lines: usize) -> Option<(Instant, String)> {
		let at = self.heard?;
		let end = Point::new(self.term.bottommost_line(), self.term.last_column());
		let cursor = self.term.grid().cursor.point.line;
		let first = (cursor - lines.saturating_sub(1)).max(self.term.topmost_line());
		let text = self
			.term
			.bounds_to_string(Point::new(first, Column(0)), end);
		let text = text.trim_end();
		(!text.is_empty()).then(|| (at, text.to_owned()))
	}

	fn hung_up(&mut self) {
		// Left in, a closed terminal is always ready and the thread would spin.
		self.open = false;
		self.pending.clear();
		self.poller.delete(&self.master).ok();
	}

	/// What the program asked the terminal. Its clipboard requests are never answered.
	fn answer(&mut self) {
		while let Ok(event) = self.asked.try_recv() {
			let reply = match event {
				Event::PtyWrite(text) => text,
				Event::TextAreaSizeRequest(format) => format(WindowSize {
					num_lines: self.size.rows,
					num_cols: self.size.columns,
					cell_width: self.size.cell_width,
					cell_height: self.size.cell_height,
				}),
				Event::ColorRequest(index, format) => {
					let own = self.term.colors()[index];
					let ours = self
						.colors
						.and_then(|(foreground, background)| match index {
							256 => Some(foreground),
							257 => Some(background),
							_ => None,
						});
					match own.or(ours.map(|[r, g, b]| Rgb { r, g, b })) {
						Some(color) => format(color),
						None => continue,
					}
				}
				Event::Title(title) => {
					self.title = Some(clean_title(&title));
					continue;
				}
				Event::ResetTitle => {
					self.title = None;
					continue;
				}
				_ => continue,
			};
			if self.pending.len() < REPLIES {
				self.pending.extend_from_slice(reply.as_bytes());
			}
		}
	}

	fn write(&mut self) {
		let mut written = 0;
		while self.open && written < self.pending.len() {
			match self.master.write(&self.pending[written..]) {
				Ok(0) => break,
				Ok(count) => written += count,
				Err(error) if error.kind() == ErrorKind::Interrupted => {}
				Err(_) => break,
			}
		}
		self.pending.drain(..written);
		let writable = self.open && !self.pending.is_empty();
		if writable != self.writable {
			let interest = polling::Event::new(PTY, true, writable);
			if self
				.poller
				.modify_with_mode(&self.master, interest, PollMode::Level)
				.is_ok()
			{
				self.writable = writable;
			}
		}
	}

	fn publish(&mut self) {
		self.dirty = false;
		let screen = screen::capture(
			&self.term,
			self.title.clone(),
			self.exit,
			self.last.as_deref(),
		);
		if self.last.as_deref() != Some(&screen) {
			let screen = Arc::new(screen);
			self.last = Some(screen.clone());
			// Only the latest matters: one not taken yet is replaced.
			self.screens
				.retain(|screens| screens.force_send(screen.clone()).is_ok());
		}
	}

	fn close(mut self) {
		let process = self.child.id();
		pty::hang_up(process);
		self.poller.delete(&self.master).ok();
		drop(self.master);
		// Time to leave cleanly before what stays is killed.
		thread::sleep(Duration::from_millis(200));
		pty::kill(process);
		// Reaped last: until here its number is still ours to signal.
		self.child.wait().ok();
	}
}

/// A title is a program's text shown as the app's own: one line, no invisible direction marks.
fn clean_title(title: &str) -> Arc<str> {
	title
		.chars()
		.filter(|c| {
			!c.is_control()
				&& !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
		})
		.take(TITLE)
		.collect::<String>()
		.into()
}
