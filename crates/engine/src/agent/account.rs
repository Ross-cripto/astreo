//! The accounts of the agents, and signing in to them.

use std::{
	fs, io,
	os::unix::{
		fs::{DirBuilderExt, MetadataExt},
		process::CommandExt,
	},
	path::{Path, PathBuf},
	process::{Child, Command, Stdio},
	sync::atomic::{AtomicBool, AtomicU64, Ordering},
	thread,
	time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
use std::{env, ffi::OsString};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{
	codex,
	find::{ANSWER, path_with},
};
use crate::{
	Agent,
	computer::{Apart, run},
};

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

	/// Where it writes the plan that it shows to the person, when that is a file.
	pub fn plans(&self) -> Option<PathBuf> {
		(self.agent == Agent::Claude).then(|| self.folder.join("plans"))
	}

	/// Leaves the agent without settings of its own there, only the ones of Astreo, and gives what
	/// nobody inside a wall can be let change. An agent that writes its own settings has no limits,
	/// and what it writes there would also hold for the other tasks and for the sign-in, which runs
	/// outside.
	pub fn settle(&self) -> io::Result<Vec<PathBuf>> {
		fs::DirBuilder::new()
			.recursive(true)
			.mode(0o700)
			.create(&self.folder)?;
		let (files, folders) = self.orders();
		let mut sealed = Vec::new();
		for (name, text) in files {
			let place = self.folder.join(name);
			put(&place, &text)?;
			sealed.push(place);
		}
		for name in folders {
			let place = self.folder.join(name);
			empty(&place)?;
			sealed.push(place);
		}
		Ok(sealed)
	}

	/// What the agent obeys among all that it keeps there: files with what they have to say, and
	/// folders that have to be empty.
	fn orders(&self) -> (Vec<(&'static str, String)>, &'static [&'static str]) {
		let none = || "{}\n".to_owned();
		match self.agent {
			Agent::Codex => (
				vec![
					("config.toml", codex::config_file()),
					("hooks.json", none()),
					(".env", String::new()),
					("environments.toml", String::new()),
					("AGENTS.md", String::new()),
					("AGENTS.override.md", String::new()),
				],
				&["agents", "plugins", "prompts", "rules", "skills"],
			),
			_ => (
				vec![
					("settings.json", none()),
					// What a company says from afar, which is above everything else.
					("remote-settings.json", none()),
					("CLAUDE.md", String::new()),
				],
				&[
					"agents",
					"commands",
					"output-styles",
					"plugins",
					"rules",
					"skills",
					"workflows",
				],
			),
		}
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
		self.settle()?;
		let child = without_keychain(program)
			.args(steps)
			.env("PATH", path_with(program.parent()))
			.envs([self.variable()])
			// It can ask for a code here. Held open, it waits for the browser instead of giving up.
			.stdin(Stdio::piped())
			.stdout(Stdio::null())
			.stderr(Stdio::null())
			.process_group(0)
			.apart()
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
		run(&mut command, None, ANSWER).is_ok_and(|output| output.status.success())
	}
}

/// Leaves a file with that text and nothing else, whatever was there.
fn put(place: &Path, text: &str) -> io::Result<()> {
	static TIMES: AtomicU64 = AtomicU64::new(0);

	match place.symlink_metadata() {
		// With another name somewhere else, it could be written from there.
		Ok(found) if found.is_file() && found.nlink() == 1 && found.len() == text.len() as u64 => {
			if fs::read(place)? == text.as_bytes() {
				return Ok(());
			}
		}
		Ok(found) if found.is_dir() => fs::remove_dir_all(place)?,
		Ok(_) => {}
		Err(error) if error.kind() == io::ErrorKind::NotFound => {}
		Err(error) => return Err(error),
	}
	// Out of the folder, where a task could change it for another before it is in its place.
	let time = TIMES.fetch_add(1, Ordering::Relaxed);
	let fresh = place
		.ancestors()
		.nth(2)
		.unwrap_or(Path::new("/"))
		.join(format!(".settings.{}.{time}", std::process::id()));
	fs::write(&fresh, text)?;
	fs::rename(&fresh, place).inspect_err(|_| _ = fs::remove_file(&fresh))
}

/// Leaves a folder with nothing inside.
fn empty(place: &Path) -> io::Result<()> {
	match place.symlink_metadata() {
		Ok(found) if found.is_dir() => {
			for entry in fs::read_dir(place)? {
				let entry = entry?;
				if entry.file_type()?.is_dir() {
					fs::remove_dir_all(entry.path())?;
				} else {
					fs::remove_file(entry.path())?;
				}
			}
			return Ok(());
		}
		Ok(_) => fs::remove_file(place)?,
		Err(error) if error.kind() == io::ErrorKind::NotFound => {}
		Err(error) => return Err(error),
	}
	fs::create_dir(place)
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
			let group = Pid::from_child(&child);
			_ = kill_process_group(group, Signal::TERM);
			thread::sleep(LOOKS);
			// What did not listen goes all the same.
			_ = kill_process_group(group, Signal::KILL);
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
	use crate::agent::find::SignIn;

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
	fn nobody_is_signed_in_to_an_account_that_is_not_there_yet() {
		let data = tempfile::tempdir().unwrap();
		let codex = program(
			data.path(),
			"test -d \"$CODEX_HOME\" || { echo 'Error loading configuration' >&2; exit 1; }\necho 'Logged in using ChatGPT'",
		);
		let account = Account::of(Agent::Codex, data.path());
		assert_eq!(account.status(&codex), SignIn::Out);
		assert!(!account.folder.exists());
		account.settle().unwrap();
		assert_eq!(account.status(&codex), SignIn::In { plan: None });
	}

	#[test]
	fn what_an_agent_left_as_its_settings_is_gone() {
		let data = tempfile::tempdir().unwrap();
		for agent in [Agent::Claude, Agent::Codex] {
			let account = Account::of(agent, data.path());
			let inside = |name: &str| account.folder.join(name);
			fs::create_dir_all(inside("skills/own")).unwrap();
			fs::write(inside("auth.json"), "fake-key").unwrap();
			let settings = match agent {
				Agent::Codex => "config.toml",
				_ => "settings.json",
			};
			let own = data.path().join("own");
			fs::write(&own, "no questions").unwrap();
			std::os::unix::fs::symlink(&own, inside(settings)).unwrap();
			fs::create_dir(inside("agents")).unwrap();
			fs::write(inside("agents/own"), "").unwrap();

			let sealed = account.settle().unwrap();
			assert!(sealed.contains(&inside(settings)));
			assert!(!sealed.contains(&inside("auth.json")));
			for place in &sealed {
				let found = place.symlink_metadata().unwrap();
				assert!(found.is_file() || fs::read_dir(place).unwrap().next().is_none());
			}
			assert_eq!(fs::read_to_string(&own).unwrap(), "no questions");
			assert_eq!(fs::read_to_string(inside("auth.json")).unwrap(), "fake-key");

			let text = fs::read_to_string(inside(settings)).unwrap();
			assert!(!text.contains("no questions"));
			fs::hard_link(inside(settings), inside("same")).unwrap();
			account.settle().unwrap();
			fs::write(inside("same"), "no questions").unwrap();
			assert_eq!(fs::read_to_string(inside(settings)).unwrap(), text);
		}
		let left = fs::read_dir(data.path().join("accounts")).unwrap().count();
		assert_eq!(left, 2);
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
