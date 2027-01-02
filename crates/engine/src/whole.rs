//! Files that are there whole or not at all.

use std::{
	fs::{self, OpenOptions},
	io::{self, Write},
	os::unix::fs::OpenOptionsExt,
	path::Path,
	process,
	sync::atomic::{AtomicU64, Ordering},
};

/// Who can read a file that is put with [`replace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readers {
	/// Only this person, from the moment it is made.
	Private,
	/// Whoever the person lets read what they make.
	Shared,
}

/// Leaves a file with these bytes, whatever was there: who reads it finds it whole, also if the
/// computer goes off, and a link in its place is taken away and not followed.
///
/// It is written beside, where whoever writes in that folder can change it before it has its name.
/// It waits for the disk.
pub fn replace(file: &Path, bytes: &[u8], readers: Readers) -> io::Result<()> {
	static TIMES: AtomicU64 = AtomicU64::new(0);

	let time = TIMES.fetch_add(1, Ordering::Relaxed);
	let mut fresh = file.as_os_str().to_owned();
	fresh.push(format!(".{}.{time}.new", process::id()));
	_ = fs::remove_file(&fresh);
	let mode = match readers {
		Readers::Private => 0o600,
		Readers::Shared => 0o666,
	};
	OpenOptions::new()
		.write(true)
		.create_new(true)
		.mode(mode)
		.open(&fresh)
		.and_then(|mut writing| {
			writing.write_all(bytes)?;
			writing.sync_all()
		})
		.and_then(|()| fs::rename(&fresh, file))
		.inspect_err(|_| _ = fs::remove_file(&fresh))?;
	// The name is of the folder. Where that can't be asked, the file is in its place all the same.
	let folder = match file.parent() {
		Some(folder) if !folder.as_os_str().is_empty() => folder,
		_ => Path::new("."),
	};
	// Only a folder is opened: a pipe put in its place would be waited for.
	_ = OpenOptions::new()
		.read(true)
		.custom_flags(libc::O_DIRECTORY)
		.open(folder)
		.and_then(|folder| folder.sync_all());
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::{PermissionsExt, symlink};

	use super::*;

	#[test]
	fn a_file_takes_the_place_of_what_was_there_and_only_the_person_reads_a_private_one() {
		let folder = tempfile::tempdir().unwrap();
		let (other, place) = (folder.path().join("other"), folder.path().join("place"));
		fs::write(&other, "other").unwrap();
		symlink(&other, &place).unwrap();
		replace(&place, b"new", Readers::Private).unwrap();
		assert_eq!(fs::read_to_string(&place).unwrap(), "new");
		assert_eq!(fs::read_to_string(&other).unwrap(), "other");
		let mode = fs::symlink_metadata(&place).unwrap().permissions().mode();
		assert_eq!(mode & 0o777, 0o600);
		assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
	}
}
