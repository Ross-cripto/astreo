//! The keys of a project, used by a task that never sees them.
//!
//! Inside the wall each key is a variable with a stand-in, which is worth nothing. The proxy opens the
//! TLS of the hosts that have keys, with a certificate that only this task trusts, and puts the value
//! where the stand-in is: only in the places where a credential goes, so that the host can't be made
//! to hand it back in a letter or a message. What the host answers is cleaned of the value.
//!
//! Every other host stays closed to us, above all those of the agents.

mod authority;
mod clean;
mod open;
mod place;
#[cfg(test)]
pub(super) mod tests;
mod trust;
mod websocket;

use std::{
	collections::BTreeMap,
	ffi::OsString,
	fmt, fs,
	io::{self, Write},
	net::TcpStream,
	os::unix::fs::OpenOptionsExt,
	path::{Path, PathBuf},
	sync::{Arc, PoisonError, RwLock},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_rustls::rustls::{self, crypto::CryptoProvider};

use crate::Secret;
use authority::Authority;
pub(super) use trust::Trust;

/// One key among all those of this computer. It is made at random, so that two folders of Astreo never
/// take each other's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct KeyId(u128);

impl KeyId {
	pub(crate) fn random() -> io::Result<Self> {
		random().map(|bytes| Self(u128::from_be_bytes(bytes)))
	}

	pub(crate) fn read(text: &str) -> Option<Self> {
		u128::from_str_radix(text, 16).ok().map(Self)
	}
}

impl fmt::Display for KeyId {
	fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(out, "{:032x}", self.0)
	}
}

impl fmt::Debug for KeyId {
	fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(out, "KeyId({self})")
	}
}

/// Those that the wall sets so that programs trust it.
pub(crate) fn certificate_variables() -> &'static [&'static str] {
	trust::VARIABLES
}

pub(crate) fn random<const SIZE: usize>() -> io::Result<[u8; SIZE]> {
	let mut bytes = [0; SIZE];
	getrandom::fill(&mut bytes).map_err(|_| io::ErrorKind::Unsupported)?;
	Ok(bytes)
}

/// A key as a task has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WallKey {
	pub id: KeyId,
	/// The variable it is in.
	pub name: String,
	/// The only hosts it is for, by their whole names. The task reaches them, by HTTPS at least.
	pub hosts: Vec<String>,
	/// What the variable says.
	pub stand_in: StandIn,
	/// Another one each time that the value is replaced.
	pub version: u32,
}

/// What a task has in the place of a value: unlike anything else, and not to be guessed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandIn(String);

impl StandIn {
	/// The one of a task, which is always the same for it: a file where it was written still works after
	/// Astreo is closed. `seed` is of the key and nobody else has it.
	pub(crate) fn of(seed: &[u8; 32], task: i64) -> Self {
		let sum = Sha256::new()
			.chain_update(seed)
			.chain_update(task.to_le_bytes())
			.finalize();
		let text: String = sum[..24].iter().map(|byte| format!("{byte:02x}")).collect();
		Self(format!("astreo_{text}"))
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

/// Where a wall has its keys from. The wall asks each time, so what this says now is what counts.
pub trait Keyring: fmt::Debug + Send + Sync {
	/// The keys that the task has. After it changes, [`Enclosure::renew_keys`](super::Enclosure::renew_keys).
	fn keys(&self) -> Vec<WallKey>;
	/// `None` if the storage of the system doesn't give it. It can wait for the person.
	fn value(&self, key: KeyId) -> Option<Secret>;
	/// The value is going out to one of its hosts.
	fn used(&self, key: KeyId);
	/// The task says that it lacks this key for this host. Both are whatever it wrote. What is given is for
	/// the task to read.
	fn ask(&self, name: &str, host: &str) -> Result<&'static str, &'static str>;
}

/// The keys of one wall, and what it takes to open the connections they are for.
pub(super) struct Keys {
	ring: Option<Arc<dyn Keyring>>,
	held: RwLock<Vec<WallKey>>,
	authority: Authority,
	/// How the hosts themselves are checked.
	roots: Arc<rustls::RootCertStore>,
	/// Of this wall, where the task can read.
	folder: PathBuf,
}

/// A shell reads it to have the variables, and it is always up to date.
const VARIABLES: &str = "env";
const ROOTS: &str = "roots.pem";
const FOR_JAVA: &str = "roots.jks";

impl Keys {
	/// Leaves in the folder the certificates that the programs of the task have to trust.
	pub(super) fn new(
		folder: PathBuf,
		trust: &Trust,
		ring: Option<Arc<dyn Keyring>>,
	) -> io::Result<Self> {
		let authority = Authority::new()?;
		write(&folder, ROOTS, &trust.with(authority.certificate()))?;
		write(&folder, FOR_JAVA, &trust.for_java(authority.certificate()))?;
		let keys = Self {
			ring,
			held: RwLock::default(),
			authority,
			roots: trust.roots.clone(),
			folder,
		};
		keys.renew()?;
		Ok(keys)
	}

	/// Adds the variables that make programs trust the certificates, and the ones that say where the keys
	/// are.
	pub(super) fn trust_in(&self, environment: &mut BTreeMap<OsString, OsString>) {
		let roots = self.folder.join(ROOTS);
		for name in trust::VARIABLES {
			environment.insert(name.into(), roots.clone().into());
		}
		let java = environment.entry("JAVA_TOOL_OPTIONS".into()).or_default();
		java.push(" -Djavax.net.ssl.trustStore=");
		java.push(self.folder.join(FOR_JAVA));
		// Claude Code reads the second one before each of its commands.
		for name in ["ASTREO_KEYS_ENV", "CLAUDE_ENV_FILE"] {
			environment.insert(name.into(), self.folder.join(VARIABLES).into());
		}
	}

	/// Takes the keys that there are now, and says which hosts have others.
	pub(super) fn renew(&self) -> io::Result<Vec<String>> {
		// Held for all of it: of two at once, the last one to ask is the last one to write.
		let mut held = self.held.write().unwrap_or_else(PoisonError::into_inner);
		let new = self
			.ring
			.as_ref()
			.map(|ring| ring.keys())
			.unwrap_or_default();
		self.write_variables(&new)?;
		let old = std::mem::replace(&mut *held, new);
		let mut hosts: Vec<_> = (old.iter().chain(&*held))
			.flat_map(|key| key.hosts.clone())
			.filter(|host| !for_host(&old, host).eq(for_host(&held, host)))
			.collect();
		hosts.sort();
		hosts.dedup();
		Ok(hosts)
	}

	/// What a program that starts now finds in its variables.
	pub(super) fn variables(&self) -> Vec<(String, String)> {
		let held = self.held.read().unwrap_or_else(PoisonError::into_inner);
		let pair = |key: &WallKey| (key.name.clone(), key.stand_in.0.clone());
		held.iter().map(pair).collect()
	}

	pub(super) fn has(&self, host: &str) -> bool {
		let held = self.held.read().unwrap_or_else(PoisonError::into_inner);
		for_host(&held, host).next().is_some()
	}

	/// Attends a connection of the task with a host that has keys, until it ends. `first` is what the
	/// task has already said in it.
	pub(super) fn attend(
		&self,
		host: &str,
		first: Vec<u8>,
		client: &TcpStream,
		server: &TcpStream,
	) -> io::Result<()> {
		let held = self.held.read().unwrap_or_else(PoisonError::into_inner);
		let keys = for_host(&held, host).cloned().collect();
		drop(held);
		open::attend(self, host, keys, first, client, server)
	}

	/// Notes what the task asks for in the address that only the wall answers, `/keys/NAME/HOST`. `None` when
	/// it has nobody to ask.
	pub(super) fn ask(&self, path: &str) -> Option<Result<&'static str, &'static str>> {
		let ring = self.ring.as_ref()?;
		let asked = path
			.strip_prefix("/keys/")
			.and_then(|asked| asked.split_once('/'));
		Some(match asked {
			Some((name, host)) => ring.ask(name, host),
			None => Err("to ask for a key, GET /keys/NAME/HOST."),
		})
	}

	fn write_variables(&self, keys: &[WallKey]) -> io::Result<()> {
		let mut text = String::new();
		for key in keys {
			// None of them has anything that a shell would understand.
			let hosts = key.hosts.join(", ");
			text += &format!("# for {hosts}\nexport {}={}\n", key.name, key.stand_in.0);
		}
		write(&self.folder, VARIABLES, text.as_bytes())
	}
}

fn for_host<'a>(keys: &'a [WallKey], host: &str) -> impl Iterator<Item = &'a WallKey> {
	(keys.iter()).filter(move |key| key.hosts.iter().any(|own| own == host))
}

/// Both ends of a connection speak with this one, because the other is ten times bigger to build.
fn provider() -> Arc<CryptoProvider> {
	#[expect(
		deprecated,
		reason = "what it lacks, keys against quantum computers, no host asks for yet"
	)]
	Arc::new(rustls::crypto::ring::default_provider())
}

/// Writes it apart and puts it in its place whole: somebody may be reading.
fn write(folder: &Path, name: &str, content: &[u8]) -> io::Result<()> {
	let fresh = folder.join(format!("{name}.new"));
	let _ = fs::remove_file(&fresh);
	let mut file = fs::OpenOptions::new()
		.write(true)
		.create_new(true)
		.mode(0o600)
		.open(&fresh)?;
	file.write_all(content)?;
	fs::rename(fresh, folder.join(name))
}
