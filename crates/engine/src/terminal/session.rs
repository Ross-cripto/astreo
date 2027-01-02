use std::sync::Arc;

use async_channel::Receiver;
use serde::{Deserialize, Serialize};

use super::{Screen, Terminal};
use crate::Halt;

/// A terminal of a task, for as long as Astreo is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SessionId(pub u64);

/// A terminal in the list of its task.
#[derive(Clone, Debug)]
pub struct Session {
	pub id: SessionId,
	/// What it was called. Without it, it is known by its number.
	pub name: Option<Arc<str>>,
	/// From 1, and different from the others of the task that are open.
	pub number: usize,
	pub stage: Stage,
}

#[derive(Clone, Debug)]
pub enum Stage {
	/// Its wall is going up, or its program is starting.
	Opening,
	/// It stays when its program ends: [`Screen::exit`] says so.
	Open(Opened),
	/// Nothing runs in it.
	Failed(Halt),
}

/// What is needed to show a terminal and to write in it, without the engine in between.
#[derive(Clone, Debug)]
pub struct Opened {
	pub terminal: Arc<Terminal>,
	/// Each screen goes to only one of those who wait for it.
	pub screens: Receiver<Arc<Screen>>,
}

/// What the person asks for about the terminals of a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalCommand {
	/// Another one, with the person's shell.
	Open,
	/// Without text it goes back to its number.
	Rename(SessionId, String),
	/// Ends what runs in it, and takes it out of the list.
	Close(SessionId),
	/// Starts once more what it ran, in its place.
	Again(SessionId),
}
