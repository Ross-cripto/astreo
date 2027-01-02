//! What the tests of the engine share.

use std::any::type_name;
use std::fmt::Display;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::{Receiver, TryRecvError};

/// How long anything is waited for: enough for a computer that is busy building.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);

/// The wait for one thing.
pub(crate) struct Patience(Instant);

impl Patience {
	pub(crate) fn new() -> Self {
		Self(Instant::now())
	}

	/// A breath before looking again. It gives up once `what` has taken too long.
	#[track_caller]
	pub(crate) fn rest(&self, what: impl Display) {
		self.check(what);
		thread::sleep(Duration::from_millis(5));
	}

	#[track_caller]
	fn check(&self, what: impl Display) {
		assert!(self.0.elapsed() < PATIENCE, "did not come: {what}");
	}
}

/// Asks until there is an answer.
#[track_caller]
pub(crate) fn eventually<T>(what: impl Display, mut ask: impl FnMut() -> Option<T>) -> T {
	let patience = Patience::new();
	loop {
		if let Some(found) = ask() {
			return found;
		}
		patience.rest(&what);
	}
}

/// The first of what is told that is wanted.
#[track_caller]
pub(crate) fn heard<U, T>(updates: &Receiver<U>, mut wanted: impl FnMut(U) -> Option<T>) -> T {
	let patience = Patience::new();
	let what = type_name::<T>();
	loop {
		match updates.try_recv() {
			Ok(update) => match wanted(update) {
				Some(found) => return found,
				None => patience.check(what),
			},
			Err(TryRecvError::Empty) => patience.rest(what),
			Err(TryRecvError::Closed) => panic!("the engine closed before it told {what}"),
		}
	}
}
