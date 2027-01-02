//! What lets the person stop something that can take half an hour.

use std::{
	io,
	process::Command,
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	time::Duration,
};

use crate::{GitError, computer::run_until_stopped};

/// Whether the person wants something to go on.
#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<AtomicBool>);

impl Stop {
	pub(super) fn now(&self) {
		self.0.store(true, Ordering::Relaxed);
	}

	pub(super) fn is_set(&self) -> bool {
		self.0.load(Ordering::Relaxed)
	}

	/// Waits for a command of git. If it is stopped or takes too long it ends, with all that it began.
	pub(super) fn wait(&self, mut command: Command, most: Duration) -> Result<(), GitError> {
		let output =
			run_until_stopped(&mut command, most, &self.0).map_err(|error| match error.kind() {
				io::ErrorKind::NotFound => GitError::NoGit,
				io::ErrorKind::TimedOut | io::ErrorKind::Interrupted => {
					GitError::Failed("it took too long".into())
				}
				_ => GitError::Failed(error.to_string()),
			})?;
		if output.status.success() {
			Ok(())
		} else {
			Err(GitError::from_git(&output.stderr))
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{thread, time::Instant};

	use rustix::process::Pid;

	use super::*;

	const LOOKS: Duration = Duration::from_millis(20);

	#[test]
	fn what_is_stopped_ends_with_all_that_it_began() {
		let here = tempfile::tempdir().unwrap();
		let stop = Stop::default();
		let begun = here.path().join("begun");
		let mut command = Command::new("sh");
		command.args(["-c", "(sleep 30; echo late) & echo $! > begun; wait"]);
		command.current_dir(here.path());
		let waits = thread::spawn({
			let stop = stop.clone();
			move || stop.wait(command, Duration::from_secs(60))
		});
		let since = Instant::now();
		let inner = loop {
			match std::fs::read_to_string(&begun) {
				Ok(number) if number.ends_with('\n') => break number.trim().parse().unwrap(),
				_ => thread::sleep(LOOKS),
			}
			assert!(since.elapsed() < Duration::from_secs(20), "it never began");
		};
		stop.now();
		assert!(waits.join().unwrap().is_err());
		let inner = Pid::from_raw(inner).unwrap();
		while rustix::process::test_kill_process(inner).is_ok() {
			assert!(since.elapsed() < Duration::from_secs(20), "it goes on");
			thread::sleep(LOOKS);
		}
	}
}
