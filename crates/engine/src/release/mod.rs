//! Newer versions of Astreo, and putting one in the place of this one.
//!
//! A release has `latest.json`, which says what version it is and the SHA-256 of each file, and
//! `latest.json.minisig`, its signature. The key that signs is made by who releases; its public half
//! is built into the program, so a file that key did not sign is never run. What is asked for is
//! those files and nothing else: nothing about the person or the computer goes with the request.
//!
//! With the person's [`update_alone`](crate::Settings::update_alone) off, only those two files are
//! read: what is newer is said, and brought when asked.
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
	sync::{
		Arc,
		mpsc::{self, RecvTimeoutError},
	},
	thread,
	time::Duration,
};

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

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

/// A newer version that is not in place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newer {
	pub version: Arc<str>,
	pub fetch: Fetch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fetch {
	/// Until the person asks for it.
	Waits,
	Comes,
	/// Nothing was changed. It can be asked again.
	Failed,
}

pub(crate) enum Order {
	/// Whether what is newer is brought without asking.
	Alone(bool),
	/// The person asks for it.
	Now,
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
/// version is in place; `None` when there is nothing newer.
pub fn update(releases: &Releases) -> Result<Option<String>, ReleaseError> {
	newest(releases)?
		.map(|found| install_found(releases, found))
		.transpose()
}

/// Held while this process is the one that unpacks: a window beside one without a window updates
/// the same copy, and the install script too, and they must not do it in the same place.
struct Alone(fs::File);

impl Drop for Alone {
	fn drop(&mut self) {
		// Closing is not enough: a process that is starting has a copy of the file for a moment.
		self.0.unlock().ok();
	}
}

/// Waits for another that is at it.
fn alone(releases: &Releases) -> io::Result<Alone> {
	let beside = releases.installed.staging();
	let folder = fs::File::open(beside.parent().unwrap_or(Path::new("/")))?;
	folder.lock()?;
	Ok(Alone(folder))
}

fn discard(folder: &Path) -> io::Result<()> {
	match fs::remove_dir_all(folder) {
		Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
		_ => Ok(()),
	}
}

struct Found {
	version: String,
	file: File,
}

/// What there is for this computer that is newer than what runs, as the signed list says.
fn newest(releases: &Releases) -> Result<Option<Found>, ReleaseError> {
	let latest = format!("{}/latest/download/latest.json", releases.from);
	let manifest = fetch::text(&latest, MANIFEST_LIMIT)?;
	let signature = fetch::text(&format!("{latest}.minisig"), MANIFEST_LIMIT)?;
	signed(&releases.key, manifest.as_bytes(), &signature)?;
	let mut manifest: Manifest =
		serde_json::from_str(&manifest).map_err(|_| ReleaseError::Unexpected)?;
	let (Some(found), Some(current)) = (numbers(&manifest.version), numbers(&releases.current))
	else {
		return Err(ReleaseError::Unexpected);
	};
	// Never back: an old release, signed as it is, could be a way to a known fault.
	if found <= current {
		return Ok(None);
	}
	let Some(file) = manifest.files.remove(&platform()) else {
		return Ok(None);
	};
	if file.name.contains(['/', '\\']) || file.name.starts_with('.') {
		return Err(ReleaseError::Unexpected);
	}
	Ok(Some(Found {
		version: manifest.version,
		file,
	}))
}

/// Says which version is in place at the end.
fn install_found(releases: &Releases, found: Found) -> Result<String, ReleaseError> {
	let _alone = alone(releases)?;
	// Another may have changed it since this one started, and that one may be newer.
	if let Some(there) = releases.installed.version()
		&& numbers(&there) >= numbers(&found.version)
	{
		return Ok(there);
	}
	let folder = releases.installed.staging();
	discard(&folder)?;
	let brought = bring(releases, &found, &folder);
	let cleaned = discard(&folder);
	brought?;
	cleaned?;
	Ok(found.version)
}

fn bring(releases: &Releases, found: &Found, folder: &Path) -> Result<(), ReleaseError> {
	let file = &found.file;
	fs::create_dir_all(folder)?;
	let archive: PathBuf = folder.join(&file.name);
	let url = format!(
		"{}/download/v{}/{}",
		releases.from, found.version, file.name
	);
	fetch::file(&url, &archive, file.size)?;
	if fs::metadata(&archive)?.len() != file.size || fetch::sha256(&archive)? != file.sha256 {
		return Err(ReleaseError::Altered);
	}
	releases.installed.replace(&archive, folder)
}

fn signed(key: &str, manifest: &[u8], signature: &str) -> Result<(), ReleaseError> {
	let key = PublicKey::from_base64(key.trim()).map_err(|_| ReleaseError::NotSigned)?;
	let signature = Signature::decode(signature).map_err(|_| ReleaseError::NotSigned)?;
	key.verify(manifest, &signature, false)
		.map_err(|_| ReleaseError::NotSigned)
}

const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How long a window of another computer waits to hear what the person chose there.
const TO_BE_TOLD: Duration = Duration::from_secs(60);

impl Releases {
	/// Looks for a newer version now and from time to time, until one is in place. `tell` hears
	/// [`Update::Release`] and [`Update::Newer`], and is asked in between, without any, whether
	/// somebody still wants to know. It ends too when what gives the orders is let go.
	///
	/// `alone` is nothing while what the person chose is still to come.
	pub(crate) fn watch(
		self,
		alone: Option<bool>,
		tell: impl Fn(Option<Update>) -> bool + Send + 'static,
	) -> mpsc::Sender<Order> {
		let (orders, ordered) = mpsc::channel();
		thread::Builder::new()
			.name("releases".into())
			.spawn(move || self.watching(alone, &ordered, &tell))
			.expect("the system can start a thread");
		orders
	}

	fn watching(
		&self,
		alone: Option<bool>,
		ordered: &mpsc::Receiver<Order>,
		tell: &impl Fn(Option<Update>) -> bool,
	) {
		let mut alone = alone.unwrap_or_else(|| match ordered.recv_timeout(TO_BE_TOLD) {
			Ok(Order::Alone(alone)) => alone,
			_ => true,
		});
		// The one the window knows of, which is only said when it has to be.
		let mut said: Option<Newer> = None;
		let mut asked = false;
		loop {
			let found = newest(self);
			if let Err(error) = &found {
				// Nothing to ask of the person: it is tried again later.
				eprintln!("astreo: no update: {error:?}");
			}
			match found {
				Ok(Some(found)) if alone || asked => {
					let seen = asked || said.is_some();
					if seen {
						say(&mut said, tell, &found.version, Fetch::Comes);
					}
					let version = found.version.clone();
					match install_found(self, found) {
						Ok(in_place) => {
							tell(Some(Update::Release(in_place.into())));
							return;
						}
						Err(error) => {
							eprintln!("astreo: no update: {error:?}");
							if seen {
								say(&mut said, tell, &version, Fetch::Failed);
							}
						}
					}
				}
				Ok(Some(found)) => say(&mut said, tell, &found.version, Fetch::Waits),
				_ => {
					if asked && let Some(Newer { version, .. }) = said.clone() {
						say(&mut said, tell, &version, Fetch::Failed);
					}
				}
			}
			asked = false;
			loop {
				match ordered.recv_timeout(EVERY) {
					Ok(Order::Now) => asked = true,
					Ok(Order::Alone(now)) => {
						let turned_on = now && !alone;
						alone = now;
						if !turned_on {
							continue;
						}
					}
					Err(RecvTimeoutError::Timeout) => {
						if !tell(None) {
							return;
						}
					}
					Err(RecvTimeoutError::Disconnected) => return,
				}
				break;
			}
		}
	}
}

/// Only what is not what was said last.
fn say(
	said: &mut Option<Newer>,
	tell: &impl Fn(Option<Update>) -> bool,
	version: &str,
	fetch: Fetch,
) {
	let newer = Newer {
		version: version.into(),
		fetch,
	};
	if said.as_ref() != Some(&newer) {
		*said = Some(newer.clone());
		tell(Some(Update::Newer(newer)));
	}
}

impl State {
	pub(crate) fn watch_releases(&mut self, releases: Releases) {
		let back = self.back();
		let tell = move |update: Option<Update>| {
			back.apply(|state| {
				if let Some(update) = update {
					state.tell(update);
				}
			})
		};
		self.releases = Some(releases.watch(Some(self.settings.update_alone), tell));
		Arc::make_mut(&mut self.data.computer).updates_itself = true;
		self.tell_computer();
	}

	pub(crate) fn order_releases(&self, order: Order) {
		if let Some(releases) = &self.releases {
			// It ends once a newer one is in place, and then there is nothing to order.
			releases.send(order).ok();
		}
	}
}
