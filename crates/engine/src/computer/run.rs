//! Runs a program to its end. It leads a group of its own, and when it is cut short, because it takes
//! or says too much or nobody wants it any more, the whole group ends with it.

use std::{
	io::{self, Read, Write},
	mem,
	process::{Child, Command, ExitStatus, Output, Stdio},
	sync::{
		Arc, Mutex, PoisonError,
		atomic::{AtomicBool, Ordering},
		mpsc::{self, Receiver, RecvTimeoutError, Sender},
	},
	thread,
	time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process_group};

use super::Apart;

/// More than this on one of its pipes is no answer, and would fill the memory.
const MOST: usize = 256 << 20;

/// A program that ended can leave another one holding its pipes open.
const PIPES: Duration = Duration::from_secs(1);

const LOOKS: Duration = Duration::from_millis(20);

/// Writes `input` to the program while it reads what it says. The error is `NotFound` when there is
/// no such program, `TimedOut` after `time` and `FileTooLarge` when it says too much.
pub(crate) fn run(
	command: &mut Command,
	input: Option<Vec<u8>>,
	time: Duration,
) -> io::Result<Output> {
	follow(command, input, time, None, MOST)
}

/// The same, which also ends, as `Interrupted`, when `stop` is set.
pub(crate) fn run_until_stopped(
	command: &mut Command,
	time: Duration,
	stop: &AtomicBool,
) -> io::Result<Output> {
	follow(command, None, time, Some(stop), MOST)
}

/// For a program whose answer is taken while it runs: its group is ended if `read` takes longer than
/// `time`, which is then the error. It has to lead a group.
pub(crate) fn watched<T>(child: &Child, time: Duration, read: impl FnOnce() -> T) -> io::Result<T> {
	let (done, over) = mpsc::channel::<()>();
	thread::scope(|scope| {
		let watch = scope.spawn(move || {
			let is_late = over.recv_timeout(time) == Err(RecvTimeoutError::Timeout);
			if is_late {
				end_group(child.id());
			}
			is_late
		});
		let value = read();
		drop(done);
		match watch.join() {
			Ok(false) => Ok(value),
			_ => Err(io::ErrorKind::TimedOut.into()),
		}
	})
}

fn end_group(leader: u32) {
	if let Some(group) = Pid::from_raw(leader as i32) {
		_ = kill_process_group(group, Signal::KILL);
	}
}

fn follow(
	command: &mut Command,
	input: Option<Vec<u8>>,
	time: Duration,
	stop: Option<&AtomicBool>,
	most: usize,
) -> io::Result<Output> {
	use std::os::unix::process::CommandExt;

	command
		.stdin(if input.is_some() {
			Stdio::piped()
		} else {
			Stdio::null()
		})
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.process_group(0);
	let mut child = command.apart().spawn()?;
	if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
		// A program that ends without reading it all says why in its status.
		thread::spawn(move || pipe.write_all(&input));
	}
	let is_too_much = Arc::new(AtomicBool::new(false));
	let (ended, ends) = mpsc::channel();
	let out = listen(child.stdout.take(), most, &is_too_much, ended.clone());
	let err = listen(child.stderr.take(), most, &is_too_much, ended);
	match wait(&mut child, &ends, &is_too_much, time, stop) {
		Ok(status) => {
			let take = |said: &Mutex<Vec<u8>>| {
				mem::take(&mut *said.lock().unwrap_or_else(PoisonError::into_inner))
			};
			Ok(Output {
				status,
				stdout: take(&out),
				stderr: take(&err),
			})
		}
		Err(error) => {
			end_group(child.id());
			_ = child.wait();
			Err(error)
		}
	}
}

/// Until it has ended and both pipes are closed, or for a moment more if another one holds them.
fn wait(
	child: &mut Child,
	ends: &Receiver<()>,
	is_too_much: &AtomicBool,
	time: Duration,
	stop: Option<&AtomicBool>,
) -> io::Result<ExitStatus> {
	let first = Duration::from_micros(50);
	let end = Instant::now() + time;
	let (mut pause, mut closed, mut held) = (first, 0, None);
	loop {
		let status = child.try_wait()?;
		if is_too_much.load(Ordering::Relaxed) {
			return Err(io::ErrorKind::FileTooLarge.into());
		}
		match status {
			Some(status) if closed == 2 => return Ok(status),
			Some(status) if Instant::now() >= *held.get_or_insert(Instant::now() + PIPES) => {
				return Ok(status);
			}
			Some(_) => {}
			None if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) => {
				return Err(io::ErrorKind::Interrupted.into());
			}
			None if Instant::now() >= end => return Err(io::ErrorKind::TimedOut.into()),
			None => {}
		}
		match ends.recv_timeout(pause) {
			Ok(()) => (closed, pause) = (closed + 1, first),
			Err(error) => {
				if error == RecvTimeoutError::Disconnected {
					thread::sleep(pause);
				}
				pause = (pause * 2).min(LOOKS);
			}
		}
	}
}

/// Gathers what comes out of a pipe, so that it is there even if the pipe never closes.
fn listen(
	pipe: Option<impl Read + Send + 'static>,
	most: usize,
	is_too_much: &Arc<AtomicBool>,
	ended: Sender<()>,
) -> Arc<Mutex<Vec<u8>>> {
	let said = Arc::new(Mutex::new(Vec::new()));
	let (kept, is_too_much) = (said.clone(), is_too_much.clone());
	thread::spawn(move || {
		if let Some(mut pipe) = pipe {
			let mut piece = [0; 16 * 1024];
			while let Ok(count @ 1..) = pipe.read(&mut piece) {
				let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
				if kept.len() + count > most {
					is_too_much.store(true, Ordering::Relaxed);
					break;
				}
				kept.extend_from_slice(&piece[..count]);
			}
		}
		_ = ended.send(());
	});
	said
}

#[cfg(test)]
mod tests {
	use super::*;

	fn shell(line: &str) -> Command {
		let mut command = Command::new("sh");
		command.args(["-c", line]);
		command
	}

	#[test]
	fn a_program_that_never_ends_is_stopped_with_all_that_it_began() {
		let here = tempfile::tempdir().unwrap();
		let mut command = shell("sleep 30 & echo $! > begun; wait");
		command.current_dir(here.path());
		let began = Instant::now();
		let error = run(&mut command, None, Duration::from_secs(2)).unwrap_err();
		assert_eq!(error.kind(), io::ErrorKind::TimedOut);
		let inner = std::fs::read_to_string(here.path().join("begun")).unwrap();
		let inner = Pid::from_raw(inner.trim().parse().unwrap()).unwrap();
		while rustix::process::test_kill_process(inner).is_ok() {
			assert!(began.elapsed() < Duration::from_secs(20), "it goes on");
			thread::sleep(LOOKS);
		}
	}

	#[test]
	fn what_is_written_comes_back_while_it_is_read() {
		let text = vec![b'a'; 1 << 20];
		let done = run(
			&mut Command::new("cat"),
			Some(text.clone()),
			Duration::from_secs(20),
		);
		assert_eq!(done.unwrap().stdout, text);
	}

	#[test]
	fn one_that_leaves_its_pipes_to_another_still_says_what_it_said() {
		let began = Instant::now();
		let done = run(
			&mut shell("echo said; sleep 30 &"),
			None,
			Duration::from_secs(20),
		);
		assert_eq!(done.unwrap().stdout, b"said\n");
		assert!(began.elapsed() < Duration::from_secs(15));
	}

	#[test]
	fn one_that_says_too_much_is_ended() {
		let time = Duration::from_secs(20);
		let error = follow(&mut Command::new("yes"), None, time, None, 1 << 16).unwrap_err();
		assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
	}
}
