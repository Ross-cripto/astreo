//! How much of the computer the code of others can take.
//!
//! The system itself stops a file that is too long and a program that multiplies. Nothing in it adds up
//! the memory of many processes, so that and the room in the disk are looked at while something runs.

use std::{
	io,
	os::unix::process::CommandExt,
	path::PathBuf,
	process::Command,
	sync::{
		Arc, Mutex, PoisonError,
		mpsc::{self, RecvTimeoutError, Sender},
	},
	thread,
	time::{Duration, Instant},
};

use super::system::{self, Crowd};
use crate::computer::leave_no_memory;

const GIB: u64 = 1 << 30;
const PAUSE: Duration = Duration::from_millis(250);
/// How long a program can take from when its command is made until it is there to be seen.
const ARRIVES: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
	/// Of all that is inside together, in bytes.
	pub memory: u64,
	/// Running at once.
	pub processes: u32,
	/// The longest file it can write, in bytes.
	pub file: u64,
	/// What has to stay free in the disk, in bytes.
	pub disk: u64,
}

impl Default for Limits {
	fn default() -> Self {
		Self {
			memory: (system::memory() / 2).clamp(2 * GIB, 12 * GIB),
			processes: 512,
			file: 4 * GIB,
			disk: 2 * GIB,
		}
	}
}

/// Why all that was inside was ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooMuch {
	Memory,
	Processes,
	/// The disk has almost no room left, whoever filled it.
	Disk,
}

/// What an enclosure has inside at a moment.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Usage {
	pub processes: u32,
	pub memory: u64,
}

/// Looks at what is inside while there is something, and ends it all when it is too much.
pub(super) struct Watch {
	limits: Limits,
	/// Something has started. It ends when this is dropped.
	started: Sender<()>,
	ended: Arc<Mutex<Option<(Instant, TooMuch)>>>,
}

impl Watch {
	pub(super) fn start(crowd: Crowd, limits: Limits, folder: PathBuf) -> io::Result<Self> {
		let (started, starts) = mpsc::channel();
		let ended = Arc::new(Mutex::default());
		let noted = ended.clone();
		thread::Builder::new()
			.name("wall limits".into())
			.spawn(move || {
				while starts.recv().is_ok() {
					let mut last = Instant::now();
					loop {
						match starts.recv_timeout(PAUSE) {
							Ok(()) => last = Instant::now(),
							Err(RecvTimeoutError::Timeout) => {}
							Err(RecvTimeoutError::Disconnected) => return,
						}
						let usage = crowd.usage();
						let much = if usage.processes > limits.processes {
							Some(TooMuch::Processes)
						} else if usage.memory > limits.memory {
							Some(TooMuch::Memory)
						} else if free(&folder).is_some_and(|free| free < limits.disk) {
							Some(TooMuch::Disk)
						} else {
							None
						};
						if let Some(much) = much.filter(|_| usage.processes > 0) {
							// Held until they are all gone: who waits for what ends finds out why, and starts
							// nothing that would end with them.
							let mut noted = noted.lock().unwrap_or_else(PoisonError::into_inner);
							*noted = Some((Instant::now(), much));
							crowd.end();
						} else if usage.processes == 0 && last.elapsed() > ARRIVES {
							break;
						}
					}
				}
			})?;
		Ok(Self {
			limits,
			started,
			ended,
		})
	}

	/// Puts in a command what the system itself keeps.
	pub(super) fn limit(&self, command: &mut Command) {
		// It counts what the person already has open, because the system counts by person. Twice as many,
		// for who looks to see that they are too many before nothing else can start.
		let processes = system::processes_of_the_person() + 2 * u64::from(self.limits.processes);
		let limits = [
			(libc::RLIMIT_NPROC, processes),
			(libc::RLIMIT_FSIZE, self.limits.file),
			(libc::RLIMIT_CORE, 0),
		];
		// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
		unsafe {
			command.pre_exec(move || {
				for (what, most) in limits {
					let mut limit: libc::rlimit = std::mem::zeroed();
					if libc::getrlimit(what, &mut limit) == -1 {
						return Err(io::Error::last_os_error());
					}
					limit.rlim_max = limit.rlim_max.min(most);
					limit.rlim_cur = limit.rlim_max;
					if libc::setrlimit(what, &limit) == -1 {
						return Err(io::Error::last_os_error());
					}
				}
				leave_no_memory()
			});
		}
		// It fails only when the thread is gone, and the wall with it.
		let _ = self.started.send(());
	}

	pub(super) fn ended(&self, since: Instant) -> Option<TooMuch> {
		let ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
		ended.filter(|(at, _)| *at >= since).map(|(_, much)| much)
	}
}

fn free(folder: &std::path::Path) -> Option<u64> {
	use std::os::unix::ffi::OsStrExt;
	let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
	// SAFETY: a list of bytes is a valid value for it, and the text lives through the call.
	unsafe {
		let mut about: libc::statvfs = std::mem::zeroed();
		(libc::statvfs(folder.as_ptr(), &mut about) == 0)
			.then(|| u64::from(about.f_bavail) * about.f_frsize as u64)
	}
}
