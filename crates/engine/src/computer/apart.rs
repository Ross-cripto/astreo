#[cfg(target_os = "macos")]
use std::ffi::c_int;
use std::{io, os::unix::process::CommandExt, process::Command};

/// For the programs that stay: they start with no open file of Astreo but the ones they are given.
///
/// macOS makes a pipe in one step and keeps it from other programs in a second one. What starts
/// between the two has it too, and then who reads from it waits until that program ends: a git that
/// had finished looked as if it was still working for as long as the computer was kept awake.
pub(crate) trait Apart {
	fn apart(&mut self) -> &mut Self;
}

impl Apart for Command {
	fn apart(&mut self) -> &mut Self {
		let leave = || {
			leave_open_files();
			io::Result::Ok(())
		};
		// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
		unsafe { self.pre_exec(leave) }
	}
}

/// Every open file but the first three is closed when the program starts. To be called between
/// `fork` and `exec`.
#[cfg(target_os = "macos")]
pub(crate) fn leave_open_files() {
	// SAFETY: calls to the system with numbers and a list of this function.
	unsafe {
		let mut files = [libc::proc_fdinfo {
			proc_fd: 0,
			proc_fdtype: 0,
		}; 1024];
		let size = size_of_val(&files) as c_int;
		let used = libc::proc_pidinfo(
			libc::getpid(),
			libc::PROC_PIDLISTFDS,
			0,
			files.as_mut_ptr().cast(),
			size,
		);
		let close_later = |file: c_int| libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC);
		if used > 0 && used < size {
			for file in &files[..used as usize / size_of::<libc::proc_fdinfo>()] {
				if file.proc_fd > 2 {
					close_later(file.proc_fd);
				}
			}
		} else {
			for file in 3..libc::getdtablesize() {
				close_later(file);
			}
		}
	}
}

/// Every open file but the first three is closed when the program starts. To be called between
/// `fork` and `exec`.
#[cfg(not(target_os = "macos"))]
pub(crate) fn leave_open_files() {
	// SAFETY: calls to the system with numbers.
	unsafe {
		if libc::syscall(
			libc::SYS_close_range,
			3,
			libc::c_uint::MAX,
			libc::CLOSE_RANGE_CLOEXEC,
		) == -1
		{
			for file in 3..libc::getdtablesize() {
				libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC);
			}
		}
	}
}

/// What breaks leaves nothing of its memory, nor does what it starts. To be called between `fork` and
/// `exec`.
///
/// Linux hands the memory of a program that breaks to the one that keeps those of the computer, and
/// nobody hears of the end until it has read it all. With as much as a page of a browser reserves that
/// takes longer than anyone waits, and what was in it stays in a file. The limit of the size of that
/// file is no use: the system hands it over with zero too, and a browser changes the limit itself.
#[cfg(target_os = "linux")]
pub(crate) fn leave_no_memory() -> io::Result<()> {
	// SAFETY: calls to the system with a text and a descriptor of this function.
	unsafe {
		let what = libc::open(
			c"/proc/self/coredump_filter".as_ptr(),
			libc::O_WRONLY | libc::O_CLOEXEC,
		);
		if what == -1 {
			let error = io::Error::last_os_error();
			// A system that was made without it keeps no memory of anyone.
			return if error.kind() == io::ErrorKind::NotFound {
				Ok(())
			} else {
				Err(error)
			};
		}
		let written = libc::write(what, c"0".as_ptr().cast(), 1);
		let error = io::Error::last_os_error();
		libc::close(what);
		if written == 1 { Ok(()) } else { Err(error) }
	}
}

/// macOS keeps none unless its owner asks for it, and then the limits of each program are enough.
#[cfg(not(target_os = "linux"))]
pub(crate) fn leave_no_memory() -> io::Result<()> {
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::{
		io::Read,
		os::fd::AsRawFd,
		time::{Duration, Instant},
	};

	use super::*;

	#[test]
	fn a_program_that_stays_does_not_hold_what_another_writes_to() {
		let (mut read, write) = io::pipe().unwrap();
		// SAFETY: a plain flag change on a descriptor of this test.
		assert_ne!(
			unsafe { libc::fcntl(write.as_raw_fd(), libc::F_SETFD, 0) },
			-1
		);
		let mut stays = Command::new("/bin/sleep")
			.arg("60")
			.apart()
			.spawn()
			.unwrap();
		drop(write);

		let start = Instant::now();
		assert_eq!(read.read(&mut [0]).unwrap(), 0);
		assert!(start.elapsed() < Duration::from_secs(30));
		stays.kill().unwrap();
		stays.wait().unwrap();
	}

	#[cfg(target_os = "linux")]
	#[test]
	fn what_a_program_starts_leaves_no_memory_either() {
		let mut command = Command::new("sh");
		command.args(["-c", "cat /proc/self/coredump_filter"]);
		// SAFETY: it only makes calls to the system.
		unsafe { command.pre_exec(leave_no_memory) };
		let said = command.output().unwrap().stdout;
		assert_eq!(said, b"00000000\n");
	}
}
