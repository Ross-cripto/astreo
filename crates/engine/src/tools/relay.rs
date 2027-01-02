//! What an agent starts to reach the tools, and how it is told to.

use std::{
	env,
	ffi::{OsStr, OsString},
	fs::File,
	io::{self, Read, Write},
	mem::ManuallyDrop,
	net::Shutdown,
	os::{fd::FromRawFd, unix::net::UnixStream},
	path::{Path, PathBuf},
	sync::OnceLock,
	thread,
};

/// The argument with which Astreo is not a window. Nobody has to know of it.
const RELAY: &str = "--tools-of-an-agent";

/// How an agent gets to its tools: the program it starts, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
	pub program: PathBuf,
	pub arguments: Vec<String>,
}

impl Door {
	pub(super) fn to(socket: &Path) -> io::Result<Self> {
		// Its folder was chosen by Astreo.
		let socket = socket.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
		Ok(Self {
			program: Self::program()?,
			arguments: vec![RELAY.into(), socket.into()],
		})
	}

	/// What has to be readable inside the box, besides the socket.
	pub fn program() -> io::Result<PathBuf> {
		// An update puts another one in its place, and then Linux says that this one was deleted.
		static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
		if let Some(program) = PROGRAM.get() {
			return Ok(program.clone());
		}
		let program = env::current_exe()?;
		Ok(PROGRAM.get_or_init(|| program).clone())
	}
}

/// The first thing of `main`. When an agent started this program to reach its tools, it carries what
/// they say to each other until one of them is gone, and then `main` has nothing else to do.
pub fn relay() -> bool {
	let mut arguments = env::args_os().skip(1);
	if arguments.next().as_deref() != Some(OsStr::new(RELAY)) {
		// So that it is known before anything can replace the program.
		_ = Door::program();
		return false;
	}
	carry(arguments.next().unwrap_or_default());
	true
}

pub(super) fn carry(socket: OsString) {
	let Ok(mut there) = UnixStream::connect(&socket) else {
		return;
	};
	let Ok(mut back) = there.try_clone() else {
		return;
	};
	thread::spawn(move || {
		pass(&mut io::stdin().lock(), &mut there);
		_ = there.shutdown(Shutdown::Write);
	});
	// SAFETY: it is open for as long as the program lives, and it is not closed here.
	let mut out = ManuallyDrop::new(unsafe { File::from_raw_fd(1) });
	pass(&mut back, &mut *out);
}

/// Each piece at once, because the other side waits for it.
fn pass(from: &mut impl Read, to: &mut impl Write) {
	let mut piece = [0; 16 * 1024];
	loop {
		let read = match from.read(&mut piece) {
			Ok(0) => return,
			Ok(read) => read,
			Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
			Err(_) => return,
		};
		if to.write_all(&piece[..read]).is_err() {
			return;
		}
	}
}
