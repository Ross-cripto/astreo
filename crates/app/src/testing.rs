//! What the tests of the app share. Those of `tests/` take this file in too.

use std::fmt::Display;
use std::thread;
use std::time::{Duration, Instant};

use gpui::VisualTestContext;

/// How long anything is waited for: enough for a computer that is busy building.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60);

/// Runs the app until it is so: the engine and the shells answer from their own threads.
#[track_caller]
pub(crate) fn until(
	cx: &mut VisualTestContext,
	what: impl Display,
	mut is_so: impl FnMut(&mut VisualTestContext) -> bool,
) {
	let start = Instant::now();
	loop {
		cx.run_until_parked();
		if is_so(cx) {
			return;
		}
		assert!(start.elapsed() < PATIENCE, "did not come: {what}");
		thread::sleep(Duration::from_millis(2));
	}
}
