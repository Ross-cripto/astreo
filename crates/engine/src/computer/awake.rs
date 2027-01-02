use std::process::{Child, Command, Stdio};

use super::Apart;
use crate::{TaskState, engine::State};

/// Keeps the computer from going to sleep while it is held. The program it runs ends with Astreo,
/// even when Astreo ends badly.
#[derive(Default)]
pub(crate) struct Awake(Option<Child>);

impl Awake {
	fn set(&mut self, wanted: bool) {
		match (&mut self.0, wanted) {
			(None, true) => {
				self.0 = command(std::process::id())
					.stdin(Stdio::null())
					.stdout(Stdio::null())
					.stderr(Stdio::null())
					.apart()
					.spawn()
					.ok();
			}
			(Some(child), false) => {
				child.kill().ok();
				child.wait().ok();
				self.0 = None;
			}
			_ => {}
		}
	}
}

impl Drop for Awake {
	fn drop(&mut self) {
		self.set(false);
	}
}

#[cfg(target_os = "macos")]
fn command(astreo: u32) -> Command {
	let mut command = Command::new("/usr/bin/caffeinate");
	command.arg("-i").arg("-w").arg(astreo.to_string());
	command
}

#[cfg(not(target_os = "macos"))]
fn command(astreo: u32) -> Command {
	let mut command = Command::new("systemd-inhibit");
	command
		.args(["--what=idle:sleep", "--who=Astreo", "--mode=block"])
		.args(["--why=Agents are working", "tail", "-f", "/dev/null"])
		.arg(format!("--pid={astreo}"));
	command
}

impl State {
	/// The engine calls it after each message, as what works changes all the time.
	pub(crate) fn keep_awake(&mut self) {
		let working = || {
			let mut tasks = self.data.world.tasks();
			tasks.any(|task| matches!(task.state, TaskState::Working { .. }))
		};
		let wanted = self.store.is_some() && self.settings.keep_awake && working();
		self.looks.awake.set(wanted);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	#[cfg(target_os = "macos")]
	fn holds_the_computer_only_while_it_is_wanted() {
		let mut awake = Awake::default();
		awake.set(true);
		let first = awake.0.as_ref().unwrap().id();
		awake.set(true);
		assert_eq!(awake.0.as_ref().unwrap().id(), first);
		awake.set(false);
		assert!(awake.0.is_none());
	}
}
