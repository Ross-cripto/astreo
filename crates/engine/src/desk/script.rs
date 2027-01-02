//! Runs the program of a guardrail behind the wall of a task.

use std::{
	fs,
	io::{self, Read},
	path::PathBuf,
	process::{Child, Command, Stdio},
	sync::{
		Arc, Mutex, PoisonError, Weak,
		atomic::{AtomicBool, Ordering},
	},
	thread,
	time::{Duration, Instant, SystemTime},
};

use rustix::process::{Pid, Signal, kill_process_group};

use super::bring::private_folder;
use crate::{
	audit::{Run, TAIL},
	computer::Apart,
	limits::{GuardrailId, Script},
	sandbox::{Enclosure, Errand, WallError},
};

/// A whole set of tests fits in it.
pub(super) const PATIENCE: Duration = Duration::from_secs(10 * 60);

/// A program that ended can leave another one holding its pipes open.
const PIPES: Duration = Duration::from_secs(1);

pub(super) struct Look {
	pub id: GuardrailId,
	pub script: Script,
	/// Where it is written: the task can read it there and not change it.
	pub scripts: PathBuf,
	/// The folder of the project in the copy.
	pub folder: PathBuf,
	pub patience: Duration,
}

impl Look {
	/// Nothing when it was stopped, or its wall is gone.
	pub fn run(&self, wall: &Weak<Enclosure>, stop: &AtomicBool) -> Option<Run> {
		let started = SystemTime::now();
		let (exit, said) = match self.start(wall)? {
			Ok((child, errand)) => self.follow(child, errand, stop)?,
			// It has to be told: what nobody could look at does not hold.
			Err(error) => (None, error),
		};
		Some(Run::of_guardrail(
			&self.script.file,
			&self.folder,
			(started, SystemTime::now()),
			exit,
			&said,
		))
	}

	fn start(&self, wall: &Weak<Enclosure>) -> Option<Result<(Child, Errand), String>> {
		let file = match self.write() {
			Ok(file) => file,
			Err(error) => return Some(Err(error.to_string())),
		};
		let program = self.script.program().unwrap_or("sh");
		// Only for a moment: closing the task waits for who has its wall.
		let wall = wall.upgrade()?;
		let command = wall.errand(program, [&file]);
		let command = command.map_err(|error| match error {
			WallError::NoProgram(_) => format!("{program} is not installed"),
			error => format!("the wall did not go up: {error:?}"),
		});
		Some(command.and_then(|(command, errand)| {
			let child = self.ready(command).apart().spawn();
			let child = child.map_err(|error| format!("{program}: {error}"))?;
			Ok((child, errand))
		}))
	}

	fn ready(&self, mut command: Command) -> Command {
		use std::os::unix::process::CommandExt;
		command
			.current_dir(&self.folder)
			.stdin(Stdio::null())
			.stdout(Stdio::piped())
			.stderr(Stdio::piped())
			.process_group(0);
		command
	}

	/// Each time again, from what the person said yes to.
	fn write(&self) -> io::Result<PathBuf> {
		let folder = self.scripts.join(&self.id.0);
		private_folder(&folder)?;
		let file = folder.join(&self.script.file);
		fs::write(&file, self.script.text())?;
		Ok(file)
	}

	fn follow(
		&self,
		mut child: Child,
		errand: Errand,
		stop: &AtomicBool,
	) -> Option<(Option<i32>, String)> {
		let said = Arc::new(Mutex::new(Vec::new()));
		let pipes: [Option<Box<dyn Read + Send>>; 2] = [
			child.stdout.take().map(|pipe| Box::new(pipe) as _),
			child.stderr.take().map(|pipe| Box::new(pipe) as _),
		];
		let readers: Vec<_> = pipes
			.into_iter()
			.flatten()
			.map(|pipe| {
				let said = said.clone();
				thread::spawn(move || keep_end(pipe, &said))
			})
			.collect();
		let end = Instant::now() + self.patience;
		let mut stopped = false;
		let exit = loop {
			match child.try_wait() {
				Ok(None) => {}
				Ok(Some(status)) => break status.code(),
				Err(_) => break None,
			}
			stopped = stop.load(Ordering::Relaxed);
			if stopped || Instant::now() > end {
				break None;
			}
			thread::sleep(Duration::from_millis(20));
		};
		// Also when it ended by itself: nothing of it goes on.
		_ = kill_process_group(Pid::from_child(&child), Signal::KILL);
		drop(errand);
		_ = child.wait();
		let end = Instant::now() + PIPES;
		while !readers.iter().all(thread::JoinHandle::is_finished) && Instant::now() < end {
			thread::sleep(Duration::from_millis(5));
		}
		let said = said.lock().unwrap_or_else(PoisonError::into_inner);
		(!stopped).then(|| (exit, String::from_utf8_lossy(&said).into_owned()))
	}
}

/// All is read, or the program would wait for ever, and only the end is kept.
fn keep_end(mut pipe: impl Read, said: &Mutex<Vec<u8>>) {
	let mut piece = [0; 8 * 1024];
	while let Ok(count @ 1..) = pipe.read(&mut piece) {
		let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
		said.extend_from_slice(&piece[..count]);
		if said.len() > 2 * TAIL {
			let extra = said.len() - TAIL;
			said.drain(..extra);
		}
	}
}

/// What of an output says how it failed: the same failure can take another time to be found.
pub(super) fn same(one: &str, other: &str) -> bool {
	fn words(text: &str) -> impl Iterator<Item = &str> {
		text.split_whitespace().filter(|word| !is_time(word))
	}
	words(one).eq(words(other))
}

/// `12ms`, `1.24s`, `(3m`, `10:42:01`.
fn is_time(word: &str) -> bool {
	let word = word.trim_matches(|c: char| !c.is_alphanumeric());
	let unit = word.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
	let is_clock = word.contains(':')
		&& word
			.chars()
			.all(|c| c.is_ascii_digit() || matches!(c, ':' | '.'));
	is_clock
		|| unit.len() < word.len() && matches!(unit, "ms" | "s" | "m" | "µs" | "us" | "ns" | "sec")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_same_failure_can_take_another_time() {
		assert!(same("2 failed in 1.24s", "2 failed in  980ms"));
		assert!(!same("2 failed in 1.24s", "1 failed in 1.24s"));
		assert!(same("10:42:01 no", "10:43:59 no"));
	}

	#[test]
	fn only_the_end_of_what_it_says_is_kept() {
		let said = Mutex::default();
		let text = "a".repeat(5 * TAIL) + "the end";
		keep_end(text.as_bytes(), &said);
		let said = said.into_inner().unwrap();
		assert!(said.len() <= 2 * TAIL && said.ends_with(b"the end"));
	}
}
