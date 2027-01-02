//! Who belongs to a session, on macOS.

pub(super) fn of_session(leader: libc::pid_t) -> Vec<libc::pid_t> {
	// SAFETY: with no buffer it only says how many there are.
	let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
	if count <= 0 {
		return Vec::new();
	}
	let mut all = vec![0 as libc::pid_t; count as usize + 64];
	let bytes = std::mem::size_of_val(all.as_slice()) as libc::c_int;
	// SAFETY: the buffer is as long as it says.
	let count = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast(), bytes) };
	all.truncate(count.max(0) as usize);
	// SAFETY: a plain query.
	all.retain(|&pid| pid > 1 && unsafe { libc::getsid(pid) } == leader);
	all
}

/// The one of macOS becomes what it starts.
pub(super) fn is_wall(_: libc::pid_t) -> bool {
	false
}
