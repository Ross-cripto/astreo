//! Terminals in the copy of a task.
//!
//! [`Terminal::start`] runs a command behind a pseudo-terminal, on a thread of its own, and tells
//! what is on its screen with [`Screen`]s: whole pictures, at most sixty a second and only when
//! something changed. What the person does goes back in as [`Key`]s, [`Mouse`]s and the like.

mod input;
mod links;
#[cfg_attr(target_os = "macos", path = "members_macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "members_linux.rs")]
mod members;
mod pty;
mod screen;
mod session;
#[cfg(test)]
mod tests;
mod worker;

use std::{
	io,
	process::Command,
	sync::{Arc, mpsc},
	time::{Duration, Instant},
};

pub use input::{Key, Mouse, MouseAction, MouseButton, Wheel};
pub use screen::{
	Attrs, Color, Cursor, CursorShape, Exit, Link, LinkSpan, Screen, ScreenLine, ScreenRun,
	Selected,
};
pub use session::{Opened, Session, SessionId, Stage, TerminalCommand};

/// How big the screen is, in cells, and each cell in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
	pub columns: u16,
	pub rows: u16,
	pub cell_width: u16,
	pub cell_height: u16,
}

/// A place on the visible screen. A row above or below it scrolls towards it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
	pub column: u16,
	pub row: i32,
	/// The pointer is on the right half of the cell.
	pub right_half: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectBy {
	Cell,
	Word,
	Line,
	/// A rectangle.
	Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
	Start(Place, SelectBy),
	Extend(Place),
	Clear,
}

#[derive(Debug)]
pub enum StartError {
	/// The system gave no pseudo-terminal or no thread.
	Terminal(io::Error),
	/// The command did not start.
	Command(io::Error),
}

impl std::fmt::Display for StartError {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Terminal(error) => write!(f, "no pseudo-terminal: {error}"),
			Self::Command(error) => write!(f, "the command did not start: {error}"),
		}
	}
}

impl std::error::Error for StartError {}

/// A command running behind a pseudo-terminal. Dropping it kills everything it started.
pub struct Terminal {
	messages: mpsc::Sender<worker::Message>,
	poller: Arc<polling::Poller>,
	process: u32,
}

impl Terminal {
	/// Starts `command`, which comes ready: what runs, where and closed in by what. Only its three
	/// standard streams and, unless it sets them, `TERM` and `COLORTERM` are changed here.
	///
	/// The receiver holds the latest screen only; it closes when the terminal is dropped.
	pub fn start(
		command: Command,
		size: Size,
	) -> Result<(Self, async_channel::Receiver<Arc<Screen>>), StartError> {
		worker::start(command, size)
	}

	/// A key that types no text by itself, or one with modifiers.
	pub fn key(&self, key: Key) {
		self.send(worker::Message::Key(key));
	}

	/// Text as typed or composed.
	pub fn text(&self, text: impl Into<String>) {
		self.send(worker::Message::Text(text.into()));
	}

	pub fn paste(&self, text: impl Into<String>) {
		self.send(worker::Message::Paste(text.into()));
	}

	/// For a program that asked for the mouse, see [`Screen::mouse`]; ignored otherwise.
	pub fn mouse(&self, mouse: Mouse) {
		self.send(worker::Message::Mouse(mouse));
	}

	/// Scrolls the history, or tells the program when it has the screen to itself.
	pub fn wheel(&self, wheel: Wheel) {
		self.send(worker::Message::Wheel(wheel));
	}

	pub fn select(&self, select: Select) {
		self.send(worker::Message::Select(select));
	}

	/// What is selected, history included. Waits for the terminal's thread, which never blocks.
	pub fn selected_text(&self) -> Option<String> {
		let (reply, answer) = mpsc::channel();
		self.send(worker::Message::SelectedText(reply));
		answer.recv_timeout(Duration::from_secs(1)).ok().flatten()
	}

	/// So many lines up to the cursor and what is under it, and when its program last wrote. Nothing
	/// when it is empty. It waits as [`Self::selected_text`] does.
	pub fn last_text(&self, lines: usize) -> Option<(Instant, String)> {
		let (reply, answer) = mpsc::channel();
		self.send(worker::Message::LastText(lines, reply));
		answer.recv_timeout(Duration::from_secs(1)).ok().flatten()
	}

	pub fn resize(&self, size: Size) {
		self.send(worker::Message::Resize(size));
	}

	/// The terminal gained or lost the keyboard.
	pub fn focus(&self, focused: bool) {
		self.send(worker::Message::Focus(focused));
	}

	/// The colours of default text and ground, for programs that ask to choose their own.
	pub fn colors(&self, foreground: [u8; 3], background: [u8; 3]) {
		self.send(worker::Message::Colors(foreground, background));
	}

	/// Ends everything it started, which has a moment to leave by itself. The screens end too. The
	/// same happens when this is dropped.
	pub fn close(&self) {
		// Said here and not only by the thread: the app may be quitting.
		pty::hang_up(self.process);
		self.send(worker::Message::Close);
	}

	fn send(&self, message: worker::Message) {
		// The thread is gone only after `Close`; there is nobody left to tell.
		if self.messages.send(message).is_ok() {
			self.poller.notify().ok();
		}
	}
}

impl std::fmt::Debug for Terminal {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_tuple("Terminal").field(&self.process).finish()
	}
}

impl Drop for Terminal {
	fn drop(&mut self) {
		self.close();
	}
}
