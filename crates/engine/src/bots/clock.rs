//! Wakes the engine when a task of a bot is due.

use std::{
	sync::mpsc::{RecvTimeoutError, Sender, channel},
	thread,
	time::{Duration, SystemTime},
};

use crate::engine::Back;

/// The thread that waits. It ends with this.
pub(super) struct Clock {
	wake: Sender<Option<SystemTime>>,
	next: Option<SystemTime>,
}

/// While the computer sleeps the waits stand still and the time does not, so it looks again.
const LOOKS: Duration = Duration::from_secs(60);

impl Clock {
	pub(super) fn start(back: Back) -> Self {
		let (wake, changes) = channel::<Option<SystemTime>>();
		thread::Builder::new()
			.name("clock of the bots".into())
			.spawn(move || {
				let mut next: Option<SystemTime> = None;
				loop {
					let heard = match next {
						Some(at) => {
							let left = at.duration_since(SystemTime::now()).unwrap_or_default();
							changes.recv_timeout(left.min(LOOKS))
						}
						None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
					};
					match heard {
						Ok(other) => next = other,
						Err(RecvTimeoutError::Timeout) => {
							if next.is_some_and(|at| at <= SystemTime::now()) {
								next = None;
								if !back.apply(|state| state.run_due(SystemTime::now())) {
									return;
								}
							}
						}
						Err(RecvTimeoutError::Disconnected) => return,
					}
				}
			})
			.expect("the system can start a thread");
		Self { wake, next: None }
	}

	/// When to wake the engine, or never.
	pub(super) fn set(&mut self, next: Option<SystemTime>) {
		if self.next != next {
			self.next = next;
			self.wake.send(next).ok();
		}
	}

	/// It has woken the engine, and waits for nothing until it is set again.
	pub(super) fn rang(&mut self) {
		self.next = None;
	}
}
