//! Whether the engine can be closed without cutting any agent off.

use std::sync::mpsc;

use crate::{Engine, engine::Message};

impl Engine {
	/// No task has its agent starting, working, stopping or waiting for an answer, and no bot is at
	/// work. False too if the engine doesn't answer. It waits for the engine's thread.
	pub fn is_idle(&self) -> bool {
		let (said, says) = mpsc::channel();
		let ask = Message::Apply(Box::new(move |state| {
			let mut tasks = state.data.world.tasks();
			let working = tasks.any(|task| state.is_at_work(task.id));
			said.send(!working && !state.bots.at_work()).ok();
		}));
		self.inbox.try_send(ask).ok();
		says.recv().unwrap_or(false)
	}
}
