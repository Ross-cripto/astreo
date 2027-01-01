use std::{
	collections::HashMap,
	fmt,
	sync::{
		Arc, Mutex, MutexGuard, PoisonError,
		atomic::{AtomicBool, Ordering},
	},
	time::{Duration, Instant},
};

use super::{KeyFailure, Secret, Vault, key_host, key_name};
use crate::{
	Agent, TaskId, Update,
	engine::Back,
	sandbox::{KeyId, Keyring, WallKey},
};

/// What an agent is told of the keys when it starts.
pub(crate) const INSTRUCTIONS: &str = "\
# Keys and secrets

The keys of this project are in environment variables. The file $ASTREO_KEYS_ENV lists them, with the \
hosts that each one is for. What a variable holds is a stand-in: the real value is put in its place on \
the way out, and only over HTTPS, to those hosts, where a credential goes (a header such as \
Authorization, a field such as api_key). Use it as you would use the key. Don't change it, encode it \
or sign with it, and never ask the person to write a key in the conversation or in a file.

If the work needs a key that is not there, ask for it by its name and the host it is for:

    curl http://astreo.internal/keys/STRIPE_API_KEY/api.stripe.com

The person decides, and it can take a while: say which key you need and why, and go on with something \
else or end your turn. Once they put it, it is in that file: . \"$ASTREO_KEYS_ENV\"";

/// The last time that it was used is shown in minutes.
const USED_EVERY: Duration = Duration::from_secs(60);
/// A task that asks for more is not asking, and the person has to read each one.
const MOST_ASKED: usize = 6;

/// The keys that one task has, where its wall takes them from.
pub(crate) struct TaskKeys {
	task: TaskId,
	agent: Agent,
	vault: Arc<dyn Vault>,
	back: Back,
	keys: Mutex<Vec<WallKey>>,
	/// What it asked for while its wall is up, also if the person said no.
	asked: Mutex<Vec<String>>,
	used: Mutex<HashMap<KeyId, Instant>>,
	/// The person knows that the storage doesn't give them.
	told: AtomicBool,
}

impl TaskKeys {
	pub(crate) fn new(task: TaskId, agent: Agent, vault: Arc<dyn Vault>, back: Back) -> Self {
		Self {
			task,
			agent,
			vault,
			back,
			keys: Mutex::default(),
			asked: Mutex::default(),
			used: Mutex::default(),
			told: AtomicBool::new(false),
		}
	}

	pub(crate) fn set(&self, mut keys: Vec<WallKey>) {
		keys.retain(|key| !(key.hosts.iter()).any(|host| self.is_of_agent(&key.name, host)));
		*lock(&self.keys) = keys;
	}

	/// The connections of an agent with its own company are never opened. With a key of the project in
	/// its variables it would also use it for itself.
	fn is_of_agent(&self, name: &str, host: &str) -> bool {
		let beginnings: &[&str] = match self.agent {
			Agent::Codex => &["CODEX_", "OPENAI_"],
			_ => &["ANTHROPIC_", "CLAUDE_"],
		};
		self.agent.hosts().contains(&host) || beginnings.iter().any(|it| name.starts_with(it))
	}
}

impl fmt::Debug for TaskKeys {
	fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(out, "TaskKeys({:?})", self.task)
	}
}

impl Keyring for TaskKeys {
	fn keys(&self) -> Vec<WallKey> {
		lock(&self.keys).clone()
	}

	fn value(&self, key: KeyId) -> Option<Secret> {
		// It can have been taken away since the wall looked.
		let has = lock(&self.keys).iter().any(|own| own.id == key);
		if !has {
			return None;
		}
		match self.vault.get(key) {
			Ok(value) => {
				self.told.store(false, Ordering::Relaxed);
				Some(value)
			}
			Err(failure) => {
				if !self.told.swap(true, Ordering::Relaxed) {
					let failure = KeyFailure::Storage(failure);
					(self.back).apply(move |state| state.tell(Update::Failed(failure.into())));
				}
				None
			}
		}
	}

	fn used(&self, key: KeyId) {
		let now = Instant::now();
		let mut used = lock(&self.used);
		if (used.get(&key)).is_none_or(|last| now.duration_since(*last) > USED_EVERY) {
			used.insert(key, now);
			self.back.apply(move |state| state.key_used(key));
		}
	}

	fn ask(&self, name: &str, host: &str) -> Result<&'static str, &'static str> {
		let name = key_name(name).map_err(
			|_| "that can't be the name of a key: letters, digits and _, and not one that the system uses.",
		)?;
		let host = key_host(host).map_err(
			|_| "after the name goes the whole name of its host, such as api.stripe.com.",
		)?;
		if self.is_of_agent(&name, &host) {
			return Err(
				"that is of the company of this very agent, and its keys are not given to it.",
			);
		}
		if lock(&self.keys).iter().any(|key| key.name == name) {
			return Err(
				"there is a key with that name: the file ASTREO_KEYS_ENV says for which hosts.",
			);
		}
		let mut asked = lock(&self.asked);
		if asked.contains(&name) {
			return Ok("the person was already asked for that one.");
		}
		if asked.len() == MOST_ASKED {
			return Err("that is too many keys. Tell the person what you need.");
		}
		asked.push(name.clone());
		let task = self.task;
		self.back
			.apply(move |state| state.key_asked(task, name, host));
		Ok(
			"the person can see it in Astreo. If they put it, it will be in the file ASTREO_KEYS_ENV.",
		)
	}
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
