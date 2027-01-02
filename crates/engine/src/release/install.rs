use std::{
	fs, io,
	path::{Path, PathBuf},
	process::Command,
	time::Duration,
};

use super::ReleaseError;
use crate::computer::run;

/// How long a copy can take to say its version: the first time, macOS looks at all of it.
const VERSION: Duration = Duration::from_secs(60);

const UNPACKING: Duration = Duration::from_secs(5 * 60);

/// A copy of Astreo that may replace itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
	/// The bundle of macOS, which is a folder.
	App(PathBuf),
	/// The one file of Linux, unpacked by the person where they can write.
	Program(PathBuf),
}

/// What runs, if it is a copy that keeps itself up to date.
///
/// On macOS, a bundle that is where it was put: one opened from its disk image, or that the system
/// moved aside to run it (translocation), is not. On Linux, a program with the file `self-update`
/// next to it, which the tarball brings and a package of the system does not: what a package manager
/// installed is its to change.
pub fn installed_at(executable: &Path) -> Option<Installed> {
	if cfg!(target_os = "macos") {
		let bundle = executable.parent()?.parent()?.parent()?;
		let inside = executable.parent()? == bundle.join("Contents/MacOS");
		let app = bundle
			.extension()
			.is_some_and(|extension| extension == "app");
		let moved = executable.starts_with("/Volumes")
			|| executable
				.components()
				.any(|part| part.as_os_str() == "AppTranslocation");
		(inside && app && !moved && bundle.join("Contents/Info.plist").is_file())
			.then(|| Installed::App(bundle.to_owned()))
	} else {
		let folder = executable.parent()?;
		folder
			.join("self-update")
			.is_file()
			.then(|| Installed::Program(executable.to_owned()))
	}
}

impl Installed {
	fn path(&self) -> &Path {
		match self {
			Self::App(path) | Self::Program(path) => path,
		}
	}

	/// Of what is in its place now, which may not be what runs. Nothing when it can't say.
	pub(super) fn version(&self) -> Option<String> {
		let program = match self {
			Self::App(bundle) => bundle.join("Contents/MacOS/astreo"),
			Self::Program(program) => program.clone(),
		};
		let mut command = Command::new(program);
		let said = run(command.arg("--version"), None, VERSION).ok()?;
		Some(String::from_utf8(said.stdout).ok()?.trim().to_owned())
			.filter(|version| super::numbers(version).is_some())
	}

	/// Where the new one is put together: next to this one, as a rename does not cross disks.
	pub(super) fn staging(&self) -> PathBuf {
		self.path().with_file_name(".astreo-update")
	}

	/// Unpacks `archive` and swaps what it brings with this one.
	pub(super) fn replace(&self, archive: &Path, folder: &Path) -> Result<(), ReleaseError> {
		let unpacked = folder.join("unpacked");
		fs::create_dir(&unpacked)?;
		// The archive is the signed one, so what is in it is ours.
		let mut tar = Command::new("tar");
		tar.arg("-xzf").arg(archive).arg("-C").arg(&unpacked);
		if !run(&mut tar, None, UNPACKING)?.status.success() {
			return Err(ReleaseError::Unexpected);
		}
		settle(&unpacked)?;
		match self {
			Self::App(bundle) => {
				let fresh = unpacked.join("Astreo.app");
				if !fresh.join("Contents/MacOS/astreo").is_file() {
					return Err(ReleaseError::Unexpected);
				}
				Ok(exchange(&fresh, bundle)?)
			}
			Self::Program(program) => {
				let fresh = unpacked.join("astreo");
				if !fresh.join("astreo").is_file() {
					return Err(ReleaseError::Unexpected);
				}
				// What goes with it first, so that a cut leaves the old one, which brings them again.
				for entry in fs::read_dir(&fresh)? {
					let entry = entry?;
					if entry.file_type()?.is_file() && entry.file_name() != "astreo" {
						fs::rename(entry.path(), program.with_file_name(entry.file_name()))?;
					}
				}
				Ok(fs::rename(fresh.join("astreo"), program)?)
			}
		}
	}
}

/// Waits for all of it to be in the disk: the swap could get there first, and a power cut would
/// then leave an empty program.
fn settle(folder: &Path) -> io::Result<()> {
	for entry in fs::read_dir(folder)? {
		let entry = entry?;
		if entry.file_type()?.is_dir() {
			settle(&entry.path())?;
		} else {
			fs::File::open(entry.path())?.sync_all()?;
		}
	}
	Ok(())
}

/// Two folders change places in one step. A folder with things in it can't be renamed over.
#[cfg(target_os = "macos")]
fn exchange(fresh: &Path, old: &Path) -> io::Result<()> {
	use std::{ffi::CString, os::unix::ffi::OsStrExt};
	let c = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
	let (fresh, old) = (c(fresh)?, c(old)?);
	// SAFETY: both are strings that end in zero and live through the call.
	let done = unsafe { libc::renamex_np(fresh.as_ptr(), old.as_ptr(), libc::RENAME_SWAP) };
	if done == 0 {
		Ok(())
	} else {
		Err(io::Error::last_os_error())
	}
}

/// Only macOS installs a folder.
#[cfg(not(target_os = "macos"))]
fn exchange(_: &Path, _: &Path) -> io::Result<()> {
	Err(io::ErrorKind::Unsupported.into())
}
