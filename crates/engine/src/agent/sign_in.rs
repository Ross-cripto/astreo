use std::{
	io,
	os::unix::process::CommandExt,
	path::Path,
	process::{Child, Command, Stdio},
	sync::atomic::{AtomicBool, Ordering},
	thread,
	time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process_group};

use super::find::path_with;
use crate::Agent;

/// How long the person has to finish in their browser.
const PATIENCE: Duration = Duration::from_secs(15 * 60);
const LOOKS: Duration = Duration::from_millis(100);

/// Runs the agent's own sign-in, which opens the browser, and waits until it ends or `stop` is set.
/// Nothing of what it says is read. True when the agent says it went well.
///
/// Only for when the person asks for it, and never on the engine's thread.
pub fn sign_in(agent: Agent, program: &Path, stop: &AtomicBool) -> io::Result<bool> {
	let steps: &[&str] = match agent {
		Agent::Claude => &["auth", "login"],
		Agent::Codex => &["login"],
		Agent::Cursor => return Err(io::ErrorKind::Unsupported.into()),
	};
	let child = Command::new(program)
		.args(steps)
		.env("PATH", path_with(program.parent()))
		// It can ask for a code here. Held open, it waits for the browser instead of giving up.
		.stdin(Stdio::piped())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.process_group(0)
		.spawn()?;
	wait(child, stop, PATIENCE)
}

/// Asks it to end with the programs it started, or its page would stay open for an answer. It has to
/// be the first of its process group.
pub(crate) fn stop_group(child: &mut Child) {
	// Once it has ended, its number can be of another program.
	if matches!(child.try_wait(), Ok(None))
		&& let Some(group) = Pid::from_raw(child.id() as i32)
	{
		_ = kill_process_group(group, Signal::TERM);
	}
}

fn wait(mut child: Child, stop: &AtomicBool, patience: Duration) -> io::Result<bool> {
	let end = Instant::now() + patience;
	loop {
		if let Some(status) = child.try_wait()? {
			return Ok(status.success());
		}
		if stop.load(Ordering::Relaxed) || Instant::now() > end {
			stop_group(&mut child);
			thread::sleep(LOOKS);
			child.kill()?;
			child.wait()?;
			return Ok(false);
		}
		thread::sleep(LOOKS);
	}
}

#[cfg(test)]
mod tests {
	use std::{fs, os::unix::fs::PermissionsExt, sync::Arc};

	use super::*;

	fn program(folder: &Path, script: &str) -> std::path::PathBuf {
		let program = folder.join("claude");
		fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
		fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
		program
	}

	#[test]
	fn it_runs_the_sign_in_of_the_agent_and_says_how_it_went() {
		let folder = tempfile::tempdir().unwrap();
		let claude = program(folder.path(), "test \"$1 $2\" = 'auth login'");
		let go = AtomicBool::new(false);
		assert!(sign_in(Agent::Claude, &claude, &go).unwrap());
		assert!(!sign_in(Agent::Codex, &claude, &go).unwrap());
	}

	#[test]
	fn the_person_can_stop_waiting() {
		let folder = tempfile::tempdir().unwrap();
		let claude = program(folder.path(), "read answer; sleep 30");
		let stop = Arc::new(AtomicBool::new(false));
		let began = Instant::now();
		let waiting = thread::spawn({
			let stop = stop.clone();
			move || sign_in(Agent::Claude, &claude, &stop)
		});
		thread::sleep(Duration::from_millis(150));
		assert!(!waiting.is_finished());
		stop.store(true, Ordering::Relaxed);
		assert!(!waiting.join().unwrap().unwrap());
		assert!(began.elapsed() < Duration::from_secs(5));
	}
}
