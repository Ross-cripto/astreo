//! The terminals of each task, each with its name.

use std::{collections::HashMap, process::Command, sync::Arc};

use super::{Screen, Size, StartError, Terminal};
use crate::TaskId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub u64);

pub struct Session {
	pub id: SessionId,
	/// Chosen by whoever opens it.
	pub name: String,
	pub terminal: Terminal,
}

/// Every open terminal. Closing one, or dropping this, kills what it runs.
#[derive(Default)]
pub struct Sessions {
	tasks: HashMap<TaskId, Vec<Session>>,
	opened: u64,
}

impl Sessions {
	pub fn open(
		&mut self,
		task: TaskId,
		name: impl Into<String>,
		command: Command,
		size: Size,
	) -> Result<(SessionId, async_channel::Receiver<Arc<Screen>>), StartError> {
		let (terminal, screens) = Terminal::start(command, size)?;
		self.opened += 1;
		let id = SessionId(self.opened);
		self.tasks.entry(task).or_default().push(Session {
			id,
			name: name.into(),
			terminal,
		});
		Ok((id, screens))
	}

	/// A task's terminals, in the order they were opened.
	pub fn of(&self, task: TaskId) -> &[Session] {
		self.tasks.get(&task).map_or(&[], Vec::as_slice)
	}

	pub fn get(&self, id: SessionId) -> Option<&Session> {
		self.tasks
			.values()
			.flatten()
			.find(|session| session.id == id)
	}

	pub fn rename(&mut self, id: SessionId, name: impl Into<String>) {
		let session = self.tasks.values_mut().flatten().find(|s| s.id == id);
		if let Some(session) = session {
			session.name = name.into();
		}
	}

	pub fn close(&mut self, id: SessionId) {
		self.tasks.retain(|_, sessions| {
			sessions.retain(|session| session.id != id);
			!sessions.is_empty()
		});
	}

	pub fn close_task(&mut self, task: TaskId) {
		self.tasks.remove(&task);
	}
}
