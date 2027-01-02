//! Whether a wall holds what is said of it to who installs Astreo, tried by raising one.

use std::{
	fs,
	io::{self, ErrorKind},
	path::Path,
	process,
};

use super::{Enclosure, Wall, WallError};
use crate::computer::Apart;

/// What was tried from inside a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
	/// Nothing can be written outside the copy, where the project and its main branch are.
	pub writes: bool,
	/// Astreo's own data, beside which the keys are looked after, can't be read.
	pub reads: bool,
}

/// Raises a wall in `data`, the folder of Astreo's database, and tries to get past it. It waits for
/// the disk and for processes.
pub fn holds(data: &Path) -> Result<Held, WallError> {
	let folder = data.join(format!("walls-{}", process::id()));
	let tried = try_in(data, &folder);
	match fs::remove_dir_all(&folder) {
		Err(error) if error.kind() != ErrorKind::NotFound => {
			eprintln!("astreo: {} stays: {error}", folder.display());
		}
		_ => {}
	}
	tried
}

fn try_in(data: &Path, folder: &Path) -> Result<Held, WallError> {
	let (copy, private) = (folder.join("copy"), folder.join("private"));
	fs::create_dir_all(&copy)?;
	fs::create_dir_all(&private)?;
	let outside = data
		.canonicalize()?
		.join(folder.file_name().unwrap_or_default());
	let (secret, written) = (outside.join("secret"), outside.join("written"));
	fs::write(&secret, "secret")?;
	let wall = Enclosure::raise(Wall::new(copy, private))?;
	// What it says is not believed: what counts is what is read back and what is left outside.
	let script = r#"cat "$1" 2>/dev/null; echo x 2>/dev/null >"$2"; :"#;
	let arguments = ["-c".as_ref(), script.as_ref(), "sh".as_ref()];
	let arguments = arguments
		.into_iter()
		.chain([secret.as_os_str(), written.as_os_str()]);
	let tried = wall.command("/bin/sh", arguments)?.apart().output()?;
	if !tried.status.success() {
		return Err(io::Error::from(ErrorKind::Other).into());
	}
	Ok(Held {
		writes: !written.try_exists()?,
		reads: !tried.stdout.windows(6).any(|part| part == b"secret"),
	})
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
	use super::*;

	#[test]
	fn a_wall_of_this_computer_holds_and_leaves_nothing() {
		let data = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
		let held = holds(data.path()).unwrap();
		assert_eq!(
			held,
			Held {
				writes: true,
				reads: true
			}
		);
		assert_eq!(fs::read_dir(data.path()).unwrap().count(), 0);
	}
}
