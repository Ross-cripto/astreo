//! What lets the person stop something that can take half an hour.

use std::{
	io::Read,
	os::unix::process::CommandExt,
	process::{Command, Stdio},
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	thread,
	time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process_group};

use crate::{GitError, computer::Apart};

const LOOKS: Duration = Duration::from_millis(20);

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
		let failed = |error: std::io::Error| GitError::Failed(error.to_string());
		command.stdin(Stdio::null()).stdout(Stdio::null());
		command.stderr(Stdio::piped()).process_group(0);
		let mut child = command
			.apart()
			.spawn()
			.map_err(|error| match error.kind() {
				std::io::ErrorKind::NotFound => GitError::NoGit,
				_ => failed(error),
			})?;
		let pipe = child.stderr.take();
		let said = thread::spawn(move || {
			let mut said = Vec::new();
			// One that is well never says more than this.
			pipe.map(|pipe| pipe.take(1 << 20).read_to_end(&mut said));
			said
		});
		let end = Instant::now() + most;
		let status = loop {
			match child.try_wait() {
				Ok(None) if !self.is_set() && Instant::now() < end => thread::sleep(LOOKS),
				Ok(status) => break status,
				Err(_) => break None,
			}
		};
		if status.is_none() {
			_ = kill_process_group(Pid::from_child(&child), Signal::KILL);
			child.wait().map_err(failed)?;
		}
		match status {
			Some(status) if status.success() => Ok(()),
			Some(_) => Err(GitError::from_git(&said.join().unwrap_or_default())),
			None => Err(GitError::Failed("it took too long".into())),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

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
