//! The Secret Service, which GNOME Keyring, KWallet and KeePassXC give.

use std::collections::HashMap;

use futures_lite::future::block_on;
use oo7::dbus::{Collection, Error, Item, Service, ServiceError};

use super::{Secret, StorageFailure, Vault};
use crate::sandbox::KeyId;

pub(super) struct Computer;

fn attributes(key: KeyId) -> HashMap<&'static str, String> {
	HashMap::from([("application", "astreo".into()), ("key", key.to_string())])
}

/// The one where the person keeps things. Another one, or a file, would be for us to decide.
async fn collection() -> Result<Collection, Error> {
	Service::new().await?.default_collection().await
}

async fn find(collection: &Collection, key: KeyId) -> Result<Item, StorageFailure> {
	let found = collection.search_items(&attributes(key)).await?;
	found.into_iter().next().ok_or(StorageFailure::Lost)
}

impl Vault for Computer {
	fn put(&self, key: KeyId, label: &str, value: &Secret) -> Result<(), StorageFailure> {
		block_on(async {
			let collection = collection().await?;
			if collection.is_locked().await? {
				collection.unlock(None).await?;
			}
			let value = oo7::Secret::text(value.reveal());
			(collection.create_item(label, &attributes(key), value, true, None)).await?;
			Ok(())
		})
	}

	fn get(&self, key: KeyId) -> Result<Secret, StorageFailure> {
		block_on(async {
			let item = find(&collection().await?, key).await?;
			if item.is_locked().await? {
				item.unlock(None).await?;
			}
			let value = item.secret().await?;
			let value = value.as_str().ok_or(StorageFailure::Lost)?;
			Ok(Secret::new(value.to_owned()))
		})
	}

	fn remove(&self, key: KeyId) -> Result<(), StorageFailure> {
		block_on(async {
			let item = match find(&collection().await?, key).await {
				Err(StorageFailure::Lost) => return Ok(()),
				found => found?,
			};
			// Nobody is asked for a password to clean: it is tried again another day.
			if item.is_locked().await? {
				return Err(StorageFailure::Refused);
			}
			Ok(item.delete(None).await?)
		})
	}
}

impl From<Error> for StorageFailure {
	fn from(error: Error) -> Self {
		match error {
			Error::Dismissed | Error::Service(ServiceError::IsLocked(_)) => Self::Refused,
			Error::Deleted | Error::Service(ServiceError::NoSuchObject(_)) => Self::Lost,
			// Nobody answers by that name, or there is no bus to ask in.
			Error::ZBus(_) | Error::IO(_) | Error::NotFound(_) => Self::Missing,
			error => Self::Other(error.to_string()),
		}
	}
}
