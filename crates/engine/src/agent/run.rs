use std::{
	io::{self, Read},
	process::{Command, Output, Stdio},
	thread,
	time::{Duration, Instant},
};

use crate::computer::Apart;

/// Runs a short program to its end, or stops it when it takes longer than `limit`.
pub(crate) fn run(command: &mut Command, limit: Duration) -> io::Result<Output> {
	let mut child = command
		.stdin(Stdio::null())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.apart()
		.spawn()?;
	let out = read_apart(child.stdout.take());
	let err = read_apart(child.stderr.take());
	let end = Instant::now() + limit;
	let status = loop {
		if let Some(status) = child.try_wait()? {
			break status;
		}
		if Instant::now() > end {
			child.kill()?;
			child.wait()?;
			return Err(io::ErrorKind::TimedOut.into());
		}
		thread::sleep(Duration::from_millis(5));
	};
	Ok(Output {
		status,
		stdout: out.recv_timeout(PIPES).unwrap_or_default(),
		stderr: err.recv_timeout(PIPES).unwrap_or_default(),
	})
}

/// A program that ended can leave another one holding its pipes open.
const PIPES: Duration = Duration::from_secs(1);

fn read_apart(pipe: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
	let (done, read) = std::sync::mpsc::channel();
	thread::spawn(move || {
		let mut bytes = Vec::new();
		if let Some(mut pipe) = pipe {
			_ = pipe.read_to_end(&mut bytes);
		}
		_ = done.send(bytes);
	});
	read
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_program_that_never_ends_is_stopped() {
		let began = Instant::now();
		let error = run(Command::new("sleep").arg("30"), Duration::from_millis(50)).unwrap_err();
		assert_eq!(error.kind(), io::ErrorKind::TimedOut);
		assert!(began.elapsed() < Duration::from_secs(5));
	}
}
