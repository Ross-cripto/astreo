//! The accounts of the agents, and signing in to them.

use std::{
	fs, io,
	os::unix::{fs::DirBuilderExt, process::CommandExt},
	path::{Path, PathBuf},
	process::{Child, Command, Stdio},
	sync::atomic::{AtomicBool, Ordering},
	thread,
	time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
use std::{env, ffi::OsString};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{
	find::{ANSWER, path_with},
	run::run,
};
use crate::Agent;

/// How long the person has to finish in their browser.
const PATIENCE: Duration = Duration::from_secs(15 * 60);
const LOOKS: Duration = Duration::from_millis(100);

/// Where an agent keeps its sign-in and its sessions for Astreo.
///
/// It is not the one it has outside: nothing behind the wall of a task can read that one.
#[derive(Clone, Debug)]
pub struct Account {
	pub agent: Agent,
	pub folder: PathBuf,
}

impl Account {
	/// The one for Astreo's folder.
	pub fn of(agent: Agent, data: &Path) -> Self {
		let name = match agent {
			Agent::Claude => "claude",
			Agent::Codex => "codex",
			Agent::Cursor => "cursor",
		};
		Self {
			agent,
			folder: data.join("accounts").join(name),
		}
	}

	/// What tells the agent to use it.
	pub fn variable(&self) -> (&'static str, &Path) {
		let name = match self.agent {
			Agent::Codex => "CODEX_HOME",
			_ => "CLAUDE_CONFIG_DIR",
		};
		(name, &self.folder)
	}

	/// Runs the agent's own sign-in, which opens the browser, and waits until it ends or `stop` is
	/// set. Nothing of what it says is read. True when the agent says it went well.
	///
	/// Only for when the person asks for it, and never on the engine's thread.
	pub fn sign_in(&self, program: &Path, stop: &AtomicBool) -> io::Result<bool> {
		let steps: &[&str] = match self.agent {
			Agent::Claude => &["auth", "login"],
			Agent::Codex => &["login"],
			Agent::Cursor => return Err(io::ErrorKind::Unsupported.into()),
		};
		fs::DirBuilder::new()
			.recursive(true)
			.mode(0o700)
			.create(&self.folder)?;
		let child = without_keychain(program)
			.args(steps)
			.env("PATH", path_with(program.parent()))
			.envs([self.variable()])
			// It can ask for a code here. Held open, it waits for the browser instead of giving up.
			.stdin(Stdio::piped())
			.stdout(Stdio::null())
			.stderr(Stdio::null())
			.process_group(0)
			.spawn()?;
		wait(child, stop, PATIENCE)
	}

	/// Runs the agent's own sign-out. True when the agent says it went well.
	///
	/// Only for when the person asks for it, and never on the engine's thread.
	pub fn sign_out(&self, program: &Path) -> bool {
		let steps: &[&str] = match self.agent {
			Agent::Claude => &["auth", "logout"],
			Agent::Codex => &["logout"],
			Agent::Cursor => return false,
		};
		let mut command = without_keychain(program);
		command
			.args(steps)
			.env("PATH", path_with(program.parent()))
			.envs([self.variable()]);
		run(&mut command, ANSWER).is_ok_and(|output| output.status.success())
	}
}

/// On macOS an agent would put its sign-in in the Keychain, which no task can open: letting one in
/// would hand it all the passwords of the person. Without it, it uses a file of its folder.
#[cfg(target_os = "macos")]
fn without_keychain(program: &Path) -> Command {
	const PROFILE: &str = r#"(version 1)
(allow default)
(deny mach-lookup (global-name "com.apple.SecurityServer"))
(deny file-read* file-write* (subpath (param "KEYS")))"#;
	let keys = env::home_dir()
		.unwrap_or_default()
		.join("Library/Keychains");
	let mut define = OsString::from("KEYS=");
	define.push(keys);
	let mut command = Command::new("/usr/bin/sandbox-exec");
	command.args(["-p", PROFILE, "-D"]).arg(define).arg(program);
	command
}

#[cfg(not(target_os = "macos"))]
fn without_keychain(program: &Path) -> Command {
	Command::new(program)
}

/// Waits for a program that is the first of its process group. True when it ended well before `stop`
/// was set and the time was up.
pub(crate) fn wait(mut child: Child, stop: &AtomicBool, patience: Duration) -> io::Result<bool> {
	let end = Instant::now() + patience;
	loop {
		if let Some(status) = child.try_wait()? {
			return Ok(status.success());
		}
		if stop.load(Ordering::Relaxed) || Instant::now() > end {
			// With the programs it started, or its page would stay open for an answer.
			if let Some(group) = Pid::from_raw(child.id() as i32) {
				_ = kill_process_group(group, Signal::TERM);
			}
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
		let claude = program(
			folder.path(),
			"test \"$1 $2\" = 'auth login' && echo in > \"$CLAUDE_CONFIG_DIR/signed\"",
		);
		let go = AtomicBool::new(false);
		let account = |agent| Account::of(agent, folder.path());
		assert!(account(Agent::Claude).sign_in(&claude, &go).unwrap());
		assert!(folder.path().join("accounts/claude/signed").exists());
		assert!(!account(Agent::Codex).sign_in(&claude, &go).unwrap());
	}

	#[test]
	fn signing_out_is_only_of_the_account_of_astreo() {
		let folder = tempfile::tempdir().unwrap();
		let claude = program(
			folder.path(),
			"test \"$1 $2\" = 'auth logout' && rm \"$CLAUDE_CONFIG_DIR/signed\"",
		);
		let account = Account::of(Agent::Claude, folder.path());
		assert!(!account.sign_out(&claude));
		fs::create_dir_all(&account.folder).unwrap();
		fs::write(account.folder.join("signed"), "").unwrap();
		assert!(account.sign_out(&claude));
		assert!(!account.folder.join("signed").exists());
	}

	#[cfg(target_os = "macos")]
	#[test]
	fn the_sign_in_never_reaches_the_keychain() {
		let folder = tempfile::tempdir().unwrap();
		let claude = program(
			folder.path(),
			"! security show-keychain-info && ! ls ~/Library/Keychains",
		);
		let account = Account::of(Agent::Claude, folder.path());
		assert!(account.sign_in(&claude, &AtomicBool::new(false)).unwrap());
	}

	#[test]
	fn the_person_can_stop_waiting() {
		let folder = tempfile::tempdir().unwrap();
		let claude = program(folder.path(), "read answer; sleep 30");
		let stop = Arc::new(AtomicBool::new(false));
		let began = Instant::now();
		let waiting = thread::spawn({
			let stop = stop.clone();
			let account = Account::of(Agent::Claude, folder.path());
			move || account.sign_in(&claude, &stop)
		});
		thread::sleep(Duration::from_millis(150));
		assert!(!waiting.is_finished());
		stop.store(true, Ordering::Relaxed);
		assert!(!waiting.join().unwrap().unwrap());
		assert!(began.elapsed() < Duration::from_secs(5));
	}
}
