//! The Keychain. Other programs of the person have to ask them before they read what is ours.

use security_framework::{
	base::Error,
	passwords::{
		PasswordOptions, delete_generic_password, generic_password, set_generic_password_options,
	},
};
use zeroize::Zeroizing;

use super::{Secret, StorageFailure, Vault};
use crate::sandbox::KeyId;

const SERVICE: &str = "Astreo";

const NOT_FOUND: i32 = -25300;
/// The person closed the question, the password was wrong, or there is nobody to ask.
const REFUSED: &[i32] = &[-128, -25293, -25308];
const NO_KEYCHAIN: &[i32] = &[-25291, -25294, -25307];

pub(super) struct Computer;

impl Vault for Computer {
	fn put(&self, key: KeyId, label: &str, value: &Secret) -> Result<(), StorageFailure> {
		let mut options = PasswordOptions::new_generic_password(SERVICE, &key.to_string());
		options.set_label(label);
		match set_generic_password_options(value.reveal().as_bytes(), options) {
			// With another label the one there was is not found, but it is in the way.
			Err(error) if error.code() == NOT_FOUND => {
				self.remove(key)?;
				let mut options = PasswordOptions::new_generic_password(SERVICE, &key.to_string());
				options.set_label(label);
				Ok(set_generic_password_options(
					value.reveal().as_bytes(),
					options,
				)?)
			}
			result => Ok(result?),
		}
	}

	fn get(&self, key: KeyId) -> Result<Secret, StorageFailure> {
		let options = PasswordOptions::new_generic_password(SERVICE, &key.to_string());
		let value = Zeroizing::new(generic_password(options)?);
		let value = str::from_utf8(&value).map_err(|_| StorageFailure::Lost)?;
		Ok(Secret::new(value.to_owned()))
	}

	fn remove(&self, key: KeyId) -> Result<(), StorageFailure> {
		match delete_generic_password(SERVICE, &key.to_string()) {
			Err(error) if error.code() != NOT_FOUND => Err(error.into()),
			_ => Ok(()),
		}
	}
}

impl From<Error> for StorageFailure {
	fn from(error: Error) -> Self {
		match error.code() {
			NOT_FOUND => Self::Lost,
			code if REFUSED.contains(&code) => Self::Refused,
			code if NO_KEYCHAIN.contains(&code) => Self::Missing,
			_ => Self::Other(error.to_string()),
		}
	}
}
