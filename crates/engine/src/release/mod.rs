//! Newer versions of Astreo, and putting one in the place of this one.
//!
//! A release has `latest.json`, which says what version it is and the SHA-256 of each file, and
//! `latest.json.minisig`, its signature. The key that signs is made by who releases; its public half
//! is built into the program, so a file that key did not sign is never run. What is asked for is
//! those files and nothing else: nothing about the person or the computer goes with the request.
//!
//! The new version is unpacked next to this one and swapped in with one rename, so the program is
//! either the old one or the new one. It is the new one the next time Astreo starts.

mod fetch;
mod install;
#[cfg(test)]
mod tests;

use std::{
	collections::HashMap,
	fs, io,
	path::{Path, PathBuf},
	sync::Arc,
	thread,
	time::Duration,
};

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

pub use install::{Installed, installed_at};

use crate::engine::{State, Update};

/// Where the releases are and what is running now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Releases {
	/// The releases of a repository, as GitHub lays them out.
	pub from: String,
	/// The public half of the key that signs them, as minisign writes it.
	pub key: String,
	/// The version that runs, as `1.2.3`.
	pub current: String,
	pub installed: Installed,
}

/// Why a newer version could not be brought. Nothing was changed.
#[derive(Debug, PartialEq, Eq)]
pub enum ReleaseError {
	/// No network, no `curl`, or there is nothing there.
	Unreachable,
	/// What is there is not signed with our key.
	NotSigned,
	/// A file is not the one that was signed.
	Altered,
	/// It is signed, but this Astreo does not understand it.
	Unexpected,
	/// It could not be written where Astreo is.
	Disk(io::ErrorKind),
}

impl From<io::Error> for ReleaseError {
	fn from(error: io::Error) -> Self {
		Self::Disk(error.kind())
	}
}

#[derive(Deserialize)]
struct Manifest {
	version: String,
	files: HashMap<String, File>,
}

#[derive(Deserialize)]
struct File {
	name: String,
	sha256: String,
	size: u64,
}

/// The name in a release of what is for this computer.
fn platform() -> String {
	format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Three numbers, so versions can be put in order.
fn numbers(version: &str) -> Option<[u64; 3]> {
	let mut parts = version.split('.').map(|part| part.parse().ok());
	let numbers = [parts.next()??, parts.next()??, parts.next()??];
	parts.next().is_none().then_some(numbers)
}

const MANIFEST_LIMIT: u64 = 64 * 1024;

/// Brings the newest release if it is newer than what runs, and puts it in its place. Says which
/// version it is; `None` when there is nothing newer.
pub fn update(releases: &Releases) -> Result<Option<String>, ReleaseError> {
	// A window beside one without looks too, and they must not unpack in the same place.
	let Some(_alone) = alone(releases)? else {
		return Ok(None);
	};
	let folder = releases.installed.staging();
	// What an earlier try left, if it was cut short.
	discard(&folder)?;
	let brought = bring(releases, &folder);
	let cleaned = discard(&folder);
	let version = brought?;
	cleaned?;
	Ok(version)
}

/// Held while this process is the one that updates.
struct Alone(fs::File);

impl Drop for Alone {
	fn drop(&mut self) {
		// Closing is not enough: a process that is starting has a copy of the file for a moment.
		self.0.unlock().ok();
	}
}

/// `None` when another process is updating this copy.
fn alone(releases: &Releases) -> io::Result<Option<Alone>> {
	let beside = releases.installed.staging();
	let folder = fs::File::open(beside.parent().unwrap_or(Path::new("/")))?;
	match folder.try_lock() {
		Ok(()) => Ok(Some(Alone(folder))),
		Err(fs::TryLockError::WouldBlock) => Ok(None),
		Err(fs::TryLockError::Error(error)) => Err(error),
	}
}

fn discard(folder: &Path) -> io::Result<()> {
	match fs::remove_dir_all(folder) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
		_ => Ok(()),
	}
}

fn bring(releases: &Releases, folder: &Path) -> Result<Option<String>, ReleaseError> {
	let latest = format!("{}/latest/download/latest.json", releases.from);
	let manifest = fetch::text(&latest, MANIFEST_LIMIT)?;
	let signature = fetch::text(&format!("{latest}.minisig"), MANIFEST_LIMIT)?;
	signed(&releases.key, manifest.as_bytes(), &signature)?;
	let manifest: Manifest =
		serde_json::from_str(&manifest).map_err(|_| ReleaseError::Unexpected)?;
	let (Some(found), Some(current)) = (numbers(&manifest.version), numbers(&releases.current))
	else {
		return Err(ReleaseError::Unexpected);
	};
	// Never back: an old release, signed as it is, could be a way to a known fault.
	if found <= current {
		return Ok(None);
	}
	let Some(file) = manifest.files.get(&platform()) else {
		return Ok(None);
	};
	if file.name.contains(['/', '\\']) || file.name.starts_with('.') {
		return Err(ReleaseError::Unexpected);
	}
	fs::create_dir_all(folder)?;
	let archive: PathBuf = folder.join(&file.name);
	let url = format!(
		"{}/download/v{}/{}",
		releases.from, manifest.version, file.name
	);
	fetch::file(&url, &archive, file.size)?;
	if fs::metadata(&archive)?.len() != file.size || fetch::sha256(&archive)? != file.sha256 {
		return Err(ReleaseError::Altered);
	}
	releases.installed.replace(&archive, folder)?;
	Ok(Some(manifest.version))
}

fn signed(key: &str, manifest: &[u8], signature: &str) -> Result<(), ReleaseError> {
	let key = PublicKey::from_base64(key.trim()).map_err(|_| ReleaseError::NotSigned)?;
	let signature = Signature::decode(signature).map_err(|_| ReleaseError::NotSigned)?;
	key.verify(manifest, &signature, false)
		.map_err(|_| ReleaseError::NotSigned)
}

const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

impl Releases {
	/// Looks for a newer version now and from time to time, until one is in place. `tell` hears which,
	/// and is asked in between, without any, whether somebody still wants to know.
	pub(crate) fn watch(self, tell: impl Fn(Option<Arc<str>>) -> bool + Send + 'static) {
		thread::Builder::new()
			.name("releases".into())
			.spawn(move || {
				loop {
					match update(&self) {
						Ok(Some(version)) => {
							tell(Some(version.into()));
							return;
						}
						Ok(None) => {}
						// Nothing to ask of the person: it is tried again later.
						Err(error) => eprintln!("astreo: no update: {error:?}"),
					}
					thread::sleep(EVERY);
					if !tell(None) {
						return;
					}
				}
			})
			.expect("the system can start a thread");
	}
}

impl State {
	pub(crate) fn watch_releases(&mut self, releases: Releases) {
		let back = self.back();
		releases.watch(move |version| {
			back.apply(|state| {
				if let Some(version) = version {
					state.tell(Update::Release(version));
				}
			})
		});
	}
}
