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
