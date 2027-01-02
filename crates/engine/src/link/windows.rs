//! The windows of this same computer, when its engine runs without one: they work with it as those
//! of a device do, over a socket that only the programs of the person reach.
//!
//! No agent does: the walls let none out to a socket that is not its own.

use std::{
	fs,
	future::pending,
	io::{self, BufRead, IsTerminal, Write},
	os::unix::fs::PermissionsExt,
	path::Path,
	sync::{Arc, mpsc},
	thread,
	time::Duration,
};

use tokio::{
	net::UnixListener,
	sync::watch,
	task::{LocalSet, spawn_local},
	time::sleep,
};

use super::visit::{self, Hosting};
use crate::{Engine, engine::Message};

impl Engine {
	/// Lets the windows of this computer work with this engine, which runs without one. They come
	/// by `socket`, with [`Engine::beside`].
	pub fn let_windows_in(&self, socket: &Path) -> io::Result<()> {
		let socket = socket.to_owned();
		let (done, is_done) = mpsc::channel();
		let open = Message::Apply(Box::new(move |state| {
			done.send(state.let_windows_in(&socket)).ok();
		}));
		self.inbox.try_send(open).ok();
		is_done
			.recv()
			.unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into()))
	}
}

/// Waits for the person, or the system, to end a program without a window, or for `also` to say
/// that it should end.
pub fn wait_to_be_stopped(also: async_channel::Receiver<()>) -> io::Result<()> {
	use tokio::signal::unix::{SignalKind, signal};

	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()?;
	runtime.block_on(async {
		let mut asked = signal(SignalKind::terminate())?;
		let mut typed = signal(SignalKind::interrupt())?;
		// Its terminal is closed. Without one, such as with `nohup`, it is meant to stay.
		let mut left = (io::stdout().is_terminal())
			.then(|| signal(SignalKind::hangup()))
			.transpose()?;
		let left = async {
			match &mut left {
				Some(left) => left.recv().await,
				None => pending().await,
			}
		};
		tokio::select! {
			_ = asked.recv() => {}
			_ = typed.recv() => {}
			_ = left => {}
			Ok(()) = also.recv() => {}
		}
		Ok(())
	})
}

/// What the person answers in the terminal of this program, wherever its input comes from.
pub fn ask_in_terminal(question: &str) -> io::Result<String> {
	let mut terminal = fs::File::options()
		.read(true)
		.write(true)
		.open("/dev/tty")?;
	// The system stops a program that reads from it while another is in front.
	if rustix::termios::tcgetpgrp(&terminal)? != rustix::process::getpgrp() {
		return Err(io::ErrorKind::NotConnected.into());
	}
	terminal.write_all(question.as_bytes())?;
	let mut answer = String::new();
	io::BufReader::new(terminal).read_line(&mut answer)?;
	Ok(answer)
}

/// Lets them in until the other end of `open` is gone.
pub(super) fn attend(
	socket: &Path,
	hosting: Arc<Hosting>,
	mut open: watch::Receiver<bool>,
) -> io::Result<()> {
	// One that died leaves it there. Who has the database open is the only one that gets here.
	match fs::remove_file(socket) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
		_ => {}
	}
	let listener = std::os::unix::net::UnixListener::bind(socket)?;
	fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
	listener.set_nonblocking(true)?;
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()?;
	let attending = async move {
		let listener = UnixListener::from_std(listener)?;
		loop {
			let came = tokio::select! {
				came = listener.accept() => came,
				_ = open.changed() => return io::Result::Ok(()),
			};
			let Ok((stream, _)) = came else {
				// There are too many files open, which passes.
				sleep(Duration::from_millis(200)).await;
				continue;
			};
			let (hosting, open) = (hosting.clone(), open.clone());
			spawn_local(async move {
				// How it ended is of no use: it comes back if it wants.
				visit::attend(stream, hosting, None, open).await.ok();
			});
		}
	};
	thread::Builder::new()
		.name("windows".into())
		.spawn(move || runtime.block_on(LocalSet::new().run_until(attending)))?;
	Ok(())
}
