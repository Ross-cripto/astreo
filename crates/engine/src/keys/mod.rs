//! The keys of each project: a name, the hosts it is for, and a value that only the storage of the
//! system has. How a task uses one without seeing it is in `sandbox/keys`.

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "linux.rs")]
mod computer;
mod records;
mod secret;
mod state;
mod task;
#[cfg(test)]
mod tests;
mod vault;

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

pub use secret::Secret;
pub(crate) use state::{KeyState, UNDO};
pub(crate) use task::{INSTRUCTIONS, TaskKeys};
pub(crate) use vault::{Memory, Vault};
use zeroize::Zeroizing;

use crate::{
	ProjectId, TaskId,
	sandbox::{KeyId, certificate_variables, host_name},
};

/// What the person sees of a key. Its value is never here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
	pub id: KeyId,
	pub project: ProjectId,
	/// The variable that it is in.
	pub name: String,
	/// Where it may go, by whole names.
	pub hosts: Vec<String>,
	/// When it last went out.
	pub used: Option<SystemTime>,
}

/// A key that a task says it lacks. An agent wrote it, so it may be a trick: the host has to be in sight
/// wherever the value is put.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedKey {
	pub task: TaskId,
	pub name: String,
	pub host: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
	/// Those of each project in the order they were put.
	pub keys: Vec<Key>,
	pub asked: Vec<AskedKey>,
	/// The last one that was taken out, while it can come back.
	pub removed: Option<Key>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum KeyCommand {
	Put {
		project: ProjectId,
		name: String,
		hosts: Vec<String>,
		#[serde(with = "secret::given")]
		value: Secret,
	},
	/// Without a value it keeps the one it has.
	Change {
		key: KeyId,
		hosts: Vec<String>,
		#[serde(with = "secret::maybe_given")]
		value: Option<Secret>,
	},
	/// It stops working at once, and for a few seconds it can come back.
	Remove(KeyId),
	UndoRemove,
	/// The person won't give a task what it asked for.
	Refuse {
		task: TaskId,
		name: String,
	},
}

/// Why a key was not kept. None says the value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyFailure {
	/// It isn't the name of a variable: letters, digits and `_`, and not a digit first.
	BadName,
	/// The system or Astreo use that variable for something else.
	ReservedName,
	/// The project has one with that name.
	TakenName,
	/// This isn't the whole name of a host of the internet.
	BadHost(String),
	NoHosts,
	/// So short that it could be found out by what is missing in an answer, or be part of any word.
	ShortValue,
	LongValue,
	/// It has line breaks, or characters that can't go in a request as they are.
	StrangeValue,
	Storage(StorageFailure),
}

/// Why the storage of the system doesn't do what was asked. There is no other place for a value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageFailure {
	/// This computer has none, or it isn't running: the Secret Service, on Linux.
	Missing,
	/// It is closed, or the person said no.
	Refused,
	/// It doesn't have that value any more.
	Lost,
	/// What the system said, for a report.
	Other(String),
}

const LONGEST_NAME: usize = 64;
const MOST_HOSTS: usize = 8;
const VALUE_LENGTHS: std::ops::RangeInclusive<usize> = 8..=8192;

/// Variables that say how programs work. With a key in one of them, they would not.
const RESERVED: &[&str] = &[
	"BASH_ENV",
	"ENV",
	"HOME",
	"IFS",
	"JAVA_TOOL_OPTIONS",
	"LANG",
	"LOGNAME",
	"NODE_OPTIONS",
	"PATH",
	"PWD",
	"SHELL",
	"TEMP",
	"TMP",
	"TMPDIR",
	"USER",
];
const RESERVED_BEGINNINGS: &[&str] = &["ASTREO_", "DYLD_", "GIT_CONFIG_", "LC_", "LD_"];

pub fn key_name(text: &str) -> Result<String, KeyFailure> {
	let name = text.trim();
	let fits = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
	if name.is_empty()
		|| name.len() > LONGEST_NAME
		|| name.starts_with(|first: char| first.is_ascii_digit())
		|| !name.bytes().all(fits)
	{
		return Err(KeyFailure::BadName);
	}
	let upper = name.to_ascii_uppercase();
	if RESERVED.contains(&&*upper)
		|| certificate_variables().contains(&&*upper)
		|| upper.ends_with("_PROXY")
		|| RESERVED_BEGINNINGS
			.iter()
			.any(|beginning| upper.starts_with(beginning))
	{
		return Err(KeyFailure::ReservedName);
	}
	Ok(name.to_owned())
}

/// The host of what was written, which can be a whole address copied from the browser.
pub fn key_host(text: &str) -> Result<String, KeyFailure> {
	let bad = || KeyFailure::BadHost(text.trim().to_owned());
	let address = text.trim();
	let address = address.strip_prefix("https://").unwrap_or(address);
	let host = address.split(['/', '?', '#']).next().unwrap_or_default();
	let host = host.strip_suffix(":443").unwrap_or(host);
	let host = host_name(host).ok_or_else(bad)?;
	// Names that this network gives, and not the internet.
	let end = host.rsplit_once('.').map(|(_, end)| end);
	if end.is_none_or(|end| ["internal", "lan", "local", "localhost"].contains(&end)) {
		return Err(bad());
	}
	Ok(host)
}

pub fn key_hosts<'a>(texts: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>, KeyFailure> {
	let mut hosts = Vec::new();
	for text in texts {
		let host = key_host(text)?;
		if hosts.len() == MOST_HOSTS {
			return Err(KeyFailure::BadHost(host));
		}
		if !hosts.contains(&host) {
			hosts.push(host);
		}
	}
	if hosts.is_empty() {
		return Err(KeyFailure::NoHosts);
	}
	Ok(hosts)
}

/// The value of what was pasted, without the blanks around it.
pub fn key_value(text: &Zeroizing<String>) -> Result<Secret, KeyFailure> {
	let value = text.trim();
	if !value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
		return Err(KeyFailure::StrangeValue);
	}
	if value.len() < *VALUE_LENGTHS.start() {
		return Err(KeyFailure::ShortValue);
	}
	if value.len() > *VALUE_LENGTHS.end() {
		return Err(KeyFailure::LongValue);
	}
	Ok(Secret::new(value.to_owned()))
}
