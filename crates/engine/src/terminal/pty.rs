//! The pseudo-terminal and the processes behind it.

use std::{
	fs::File,
	io,
	os::{
		fd::{AsRawFd, FromRawFd, OwnedFd},
		unix::process::CommandExt,
	},
	process::{Child, Command, Stdio},
};

use super::{Exit, Size, StartError, members};
use crate::computer::Apart;

/// Opens a pseudo-terminal and starts `command` as the leader of a new session on it.
pub(super) fn spawn(mut command: Command, size: Size) -> Result<(File, Child), StartError> {
	let (master, slave) = open(size).map_err(StartError::Terminal)?;
	let set = |name: &str, value: &str, command: &mut Command| {
		if !command.get_envs().any(|(key, _)| key == name) {
			command.env(name, value);
		}
	};
	set("TERM", "xterm-256color", &mut command);
	set("COLORTERM", "truecolor", &mut command);
	let clone = || slave.try_clone().map_err(StartError::Terminal);
	command
		.stdin(Stdio::from(clone()?))
		.stdout(Stdio::from(clone()?))
		.stderr(Stdio::from(slave));
	// SAFETY: only async-signal-safe calls between fork and exec.
	unsafe {
		command.pre_exec(|| {
			if libc::setsid() == -1 {
				// Whoever prepared the command made it lead a group, and a leader can't start a
				// session: go back to the parent's group first.
				libc::setpgid(0, libc::getpgid(libc::getppid()));
				if libc::setsid() == -1 {
					return Err(io::Error::last_os_error());
				}
			}
			if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
				return Err(io::Error::last_os_error());
			}
			for signal in [
				libc::SIGCHLD,
				libc::SIGHUP,
				libc::SIGINT,
				libc::SIGQUIT,
				libc::SIGTERM,
				libc::SIGALRM,
				libc::SIGTSTP,
				libc::SIGTTIN,
				libc::SIGTTOU,
			] {
				libc::signal(signal, libc::SIG_DFL);
			}
			Ok(())
		});
	}
	let child = command.apart().spawn().map_err(StartError::Command)?;
	// `command` holds our copies of the slave; without dropping it the end would never be seen.
	drop(command);
	Ok((File::from(master), child))
}

fn open(size: Size) -> io::Result<(OwnedFd, OwnedFd)> {
	let (mut master, mut slave) = (-1, -1);
	let mut window = window_size(size);
	// SAFETY: the pointers are to locals that outlive the call.
	let opened = unsafe {
		libc::openpty(
			&mut master,
			&mut slave,
			std::ptr::null_mut(),
			std::ptr::null_mut(),
			&mut window,
		)
	};
	if opened == -1 {
		return Err(io::Error::last_os_error());
	}
	// SAFETY: openpty just gave us these two and nobody else holds them.
	let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
	for fd in [&master, &slave] {
		// SAFETY: plain flag changes on descriptors we own.
		if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
			return Err(io::Error::last_os_error());
		}
	}
	// SAFETY: as above.
	unsafe {
		let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
		if flags == -1
			|| libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) == -1
		{
			return Err(io::Error::last_os_error());
		}
		// So the line editor erases a whole character, not one of its bytes.
		let mut modes: libc::termios = std::mem::zeroed();
		if libc::tcgetattr(slave.as_raw_fd(), &mut modes) == 0 {
			modes.c_iflag |= libc::IUTF8;
			libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &modes);
		}
	}
	Ok((master, slave))
}

fn window_size(size: Size) -> libc::winsize {
	libc::winsize {
		ws_row: size.rows,
		ws_col: size.columns,
		ws_xpixel: size.columns.saturating_mul(size.cell_width),
		ws_ypixel: size.rows.saturating_mul(size.cell_height),
	}
}

pub(super) fn resize(master: &File, size: Size) {
	let window = window_size(size);
	// SAFETY: the kernel only reads the struct. It fails only once the terminal is gone.
	unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &window) };
}

/// Blocks until the child ends, without reaping it: while it is not reaped its number can't be
/// given to another process, so its session can still be signalled safely.
pub(super) fn wait(process: u32) -> Option<Exit> {
	loop {
		// SAFETY: `info` is written by the kernel before it is read.
		let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
		let waited = unsafe {
			libc::waitid(
				libc::P_PID,
				process as libc::id_t,
				&mut info,
				libc::WEXITED | libc::WNOWAIT,
			)
		};
		if waited == -1 {
			if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
				continue;
			}
			return None;
		}
		// SAFETY: `waitid` filled the fields of a child's end.
		let status = unsafe { info.si_status() };
		return Some(if info.si_code == libc::CLD_EXITED {
			Exit::Code(status)
		} else {
			Exit::Signal(status)
		});
	}
}

/// Whether there is more in its session than the shell and what closes it in.
pub(super) fn started_something(process: u32) -> bool {
	let mut members = members::of_session(process as libc::pid_t);
	members.retain(|&member| !members::is_wall(member));
	members.len() > 1
}

fn signal_session(process: u32, signal: libc::c_int) {
	let leader = process as libc::pid_t;
	// A job may have its own group, so each member is named, not only the leader's group.
	for member in members::of_session(leader) {
		// SAFETY: signalling cannot break memory safety.
		unsafe { libc::kill(member, signal) };
	}
	// SAFETY: as above.
	unsafe { libc::killpg(leader, signal) };
}

pub(super) fn hang_up(process: u32) {
	signal_session(process, libc::SIGHUP);
	signal_session(process, libc::SIGCONT);
}

pub(super) fn kill(process: u32) {
	signal_session(process, libc::SIGKILL);
}
