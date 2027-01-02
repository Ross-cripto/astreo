//! Whether the engine can be closed without cutting anything off.

use std::sync::mpsc;

use crate::{Engine, engine::Message};

impl Engine {
	/// No task has its agent starting, working, stopping or waiting for an answer, no bot is at
	/// work, nothing that was started in a terminal goes on, and no web is on. False too if the
	/// engine doesn't answer. It waits for the engine's thread.
	pub fn is_idle(&self) -> bool {
		let (said, says) = mpsc::channel();
		let ask = Message::Apply(Box::new(move |state| {
			let mut tasks = state.data.world.tasks();
			let working = tasks.any(|task| state.is_at_work(task.id))
				|| state.bots.at_work()
				|| state.webs.are_on()
				|| state.runs_in_a_terminal();
			said.send(!working).ok();
		}));
		self.inbox.try_send(ask).ok();
		says.recv().unwrap_or(false)
	}
}
