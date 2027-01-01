use std::{
	collections::HashMap,
	sync::{Mutex, PoisonError},
};

use super::{Secret, StorageFailure};
use crate::sandbox::KeyId;

/// Where the values are. Every call can wait for the person, who may have to open it.
pub(crate) trait Vault: Send + Sync {
	/// Keeps it in the place of what this key had. `label` is what the person finds if they look there.
	fn put(&self, key: KeyId, label: &str, value: &Secret) -> Result<(), StorageFailure>;
	fn get(&self, key: KeyId) -> Result<Secret, StorageFailure>;
	/// It is fine if it was not there.
	fn remove(&self, key: KeyId) -> Result<(), StorageFailure>;
}

/// For an engine that keeps nothing.
#[derive(Default)]
pub(crate) struct Memory(Mutex<HashMap<KeyId, Secret>>);

impl Vault for Memory {
	fn put(&self, key: KeyId, _: &str, value: &Secret) -> Result<(), StorageFailure> {
		let mut values = self.0.lock().unwrap_or_else(PoisonError::into_inner);
		values.insert(key, value.clone());
		Ok(())
	}

	fn get(&self, key: KeyId) -> Result<Secret, StorageFailure> {
		let values = self.0.lock().unwrap_or_else(PoisonError::into_inner);
		values.get(&key).cloned().ok_or(StorageFailure::Lost)
	}

	fn remove(&self, key: KeyId) -> Result<(), StorageFailure> {
		let mut values = self.0.lock().unwrap_or_else(PoisonError::into_inner);
		values.remove(&key);
		Ok(())
	}
}
