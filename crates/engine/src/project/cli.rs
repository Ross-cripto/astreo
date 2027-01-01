//! Runs the programs this part and `forge` need, and reads the little of git they need.

use std::{
	ffi::OsStr,
	io::{Read, Write},
	path::Path,
	process::{Command, Stdio},
	sync::mpsc,
	thread,
	time::{Duration, Instant},
};

use super::Error;
use crate::{GitError, git::run::Git};

/// More than this from a program is not read, so a runaway one cannot fill the memory.
const MOST_OUTPUT: u64 = 256 * 1024 * 1024;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Names and texts as they are, whatever the person likes to see in a terminal.
const PLAIN: [&str; 4] = ["-c", "core.quotePath=false", "-c", "color.ui=false"];

pub(crate) struct Output {
	pub code: Option<i32>,
	pub stdout: Vec<u8>,
	pub stderr: String,
}

pub(crate) enum RunError {
	NotFound,
	TimedOut,
	Io(String),
}

/// Runs `command` without a shell, writes `input` to it and ends it after `timeout`.
pub(crate) fn run(
	mut command: Command,
	input: Option<Vec<u8>>,
	timeout: Duration,
) -> Result<Output, RunError> {
	command
		.stdin(if input.is_some() {
			Stdio::piped()
		} else {
			Stdio::null()
		})
		.stdout(Stdio::piped())
		.stderr(Stdio::piped());
	let mut child = command.spawn().map_err(|error| match error.kind() {
		std::io::ErrorKind::NotFound => RunError::NotFound,
		_ => RunError::Io(error.to_string()),
	})?;
	if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
		// A program that ends without reading it all says why in its status.
		thread::spawn(move || pipe.write_all(&input).ok());
	}
	let stdout = read_apart(child.stdout.take());
	let stderr = read_apart(child.stderr.take());
	let end = Instant::now() + timeout;
	let left = || end.saturating_duration_since(Instant::now());
	// The pipes are waited on first: a program may leave another one holding them after it ends.
	let read = stdout
		.recv_timeout(left())
		.and_then(|out| stderr.recv_timeout(left()).map(|err| (out, err)));
	let Ok((stdout, stderr)) = read else {
		child.kill().ok();
		child.wait().ok();
		return Err(RunError::TimedOut);
	};
	let mut pause = Duration::from_micros(200);
	loop {
		match child.try_wait() {
			Ok(Some(status)) => {
				return Ok(Output {
					code: status.code(),
					stdout,
					stderr: String::from_utf8_lossy(&stderr).into_owned(),
				});
			}
			Ok(None) if left().is_zero() => {
				child.kill().ok();
				child.wait().ok();
				return Err(RunError::TimedOut);
			}
			Ok(None) => thread::sleep(pause),
			Err(error) => return Err(RunError::Io(error.to_string())),
		}
		pause = (pause * 2).min(Duration::from_millis(20));
	}
}

fn read_apart(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
	let (done, result) = mpsc::channel();
	thread::spawn(move || {
		let mut bytes = Vec::new();
		if let Some(pipe) = pipe {
			pipe.take(MOST_OUTPUT).read_to_end(&mut bytes).ok();
		}
		done.send(bytes).ok();
	});
	result
}

/// A `git` that reads `folder` without running what its settings may name, and never asks.
pub(crate) fn git_command(program: &OsStr, folder: &Path) -> Command {
	let mut command = Command::new(program);
	command.current_dir(folder);
	for setting in [
		"core.fsmonitor=false",
		"core.hooksPath=/dev/null",
		"core.quotePath=false",
		"log.showSignature=false",
		"color.ui=false",
	] {
		command.args(["-c", setting]);
	}
	// Any of these would point git somewhere other than `folder`.
	for name in [
		"GIT_DIR",
		"GIT_WORK_TREE",
		"GIT_INDEX_FILE",
		"GIT_NAMESPACE",
		"GIT_COMMON_DIR",
	] {
		command.env_remove(name);
	}
	command
		.env("GIT_TERMINAL_PROMPT", "0")
		.env("GIT_OPTIONAL_LOCKS", "0")
		.env("LC_ALL", "C");
	command
}

/// What `git` says in `folder`. Nothing that a repository or a person configured is run: what is
/// asked here only reads, and the folder can be anyone's.
pub(crate) fn git<S: AsRef<OsStr>>(folder: &Path, args: &[S]) -> Result<Vec<u8>, Error> {
	git_told(folder, args, None)
}

/// The same, for what `git` reads from its input.
pub(crate) fn git_told<S: AsRef<OsStr>>(
	folder: &Path,
	args: &[S],
	input: Option<Vec<u8>>,
) -> Result<Vec<u8>, Error> {
	if !folder.is_dir() {
		return Err(Error::NotFound);
	}
	let mut command = Git::reading(folder).command(PLAIN)?;
	command.args(args);
	let output = run(command, input, GIT_TIMEOUT).map_err(|error| match error {
		RunError::NotFound => Error::NoGit,
		RunError::TimedOut => Error::TimedOut,
		RunError::Io(detail) => Error::Failed(detail),
	})?;
	if output.code == Some(0) {
		Ok(output.stdout)
	} else if output.stderr.contains("not a git repository") {
		Err(Error::NotARepository)
	} else {
		Err(Error::Failed(output.stderr.trim().to_owned()))
	}
}

impl From<GitError> for Error {
	fn from(error: GitError) -> Self {
		match error {
			GitError::NoGit => Self::NoGit,
			GitError::NotARepository => Self::NotARepository,
			GitError::NotOwned => Self::NotOwned,
			GitError::Gone => Self::NotFound,
			GitError::Failed(detail) => Self::Failed(detail),
			other => Self::Failed(format!("{other:?}")),
		}
	}
}

/// A revision is given to git as one, never as an option.
pub(crate) fn checked_revision(revision: &str) -> Result<&str, Error> {
	if revision.is_empty() || revision.starts_with('-') || revision.contains(['\0', ':']) {
		Err(Error::NotFound)
	} else {
		Ok(revision)
	}
}
