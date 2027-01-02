//! Who belongs to a session, on Linux.

pub(super) fn of_session(leader: libc::pid_t) -> Vec<libc::pid_t> {
	let Ok(entries) = std::fs::read_dir("/proc") else {
		return Vec::new();
	};
	entries
		.filter_map(|entry| {
			entry
				.ok()?
				.file_name()
				.to_str()?
				.parse::<libc::pid_t>()
				.ok()
		})
		// SAFETY: a plain query.
		.filter(|&pid| pid > 1 && unsafe { libc::getsid(pid) } == leader)
		.collect()
}

/// Whether it is bubblewrap, which stays around what it starts.
pub(super) fn is_wall(process: libc::pid_t) -> bool {
	std::fs::read(format!("/proc/{process}/comm")).is_ok_and(|name| name == b"bwrap\n")
}
