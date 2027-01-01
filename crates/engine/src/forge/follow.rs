//! Looking at a pull request again and again, gently.

use std::{
	sync::{
		Arc,
		mpsc::{Receiver, RecvTimeoutError},
	},
	time::Duration,
};

use super::{CheckState, Error, Merging, PullRequest, State};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

/// How long to wait before looking again, after `still` looks in a row that found the same. None
/// when there is no use in looking until the person does something.
pub fn next_wait(found: Result<&PullRequest, &Error>, still: u32) -> Option<Duration> {
	let (first, most) = match found {
		Ok(pr) => match pr.state {
			State::Merged { .. } | State::Closed => return None,
			State::Open | State::Draft => {
				let busy = pr.merging == Merging::Unknown
					|| pr.checks.iter().any(|check| {
						matches!(check.state, CheckState::Pending | CheckState::Running)
					});
				if busy {
					(20 * SECOND, 2 * MINUTE)
				} else {
					(MINUTE, 15 * MINUTE)
				}
			}
		},
		Err(Error::Offline | Error::TimedOut | Error::Failed(_)) => (30 * SECOND, 10 * MINUTE),
		Err(Error::RateLimited) => (15 * MINUTE, 60 * MINUTE),
		Err(_) => return None,
	};
	Some((first * 2_u32.saturating_pow(still.min(16))).min(most))
}

/// Looks with `read` until the pull request is merged or closed, and tells only what is new.
///
/// It takes its thread. Sending to `poke` looks at once; dropping its sender ends it, as does
/// `tell` returning false, which is what `Back::apply` returns once the engine is gone.
pub fn follow(
	mut read: impl FnMut() -> Result<PullRequest, Error>,
	poke: &Receiver<()>,
	mut tell: impl FnMut(Result<Arc<PullRequest>, Error>) -> bool,
) {
	let mut last: Option<Result<Arc<PullRequest>, Error>> = None;
	let mut still = 0;
	loop {
		let found = read().map(Arc::new);
		if last.as_ref() == Some(&found) {
			still += 1;
		} else {
			still = 0;
			if !tell(found.clone()) {
				return;
			}
		}
		let Some(wait) = next_wait(found.as_deref(), still) else {
			return;
		};
		last = Some(found);
		match poke.recv_timeout(wait) {
			// Someone is looking: start over being quick.
			Ok(()) => still = 0,
			Err(RecvTimeoutError::Timeout) => {}
			Err(RecvTimeoutError::Disconnected) => return,
		}
	}
}
