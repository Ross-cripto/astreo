use std::{fmt, sync::Arc};

use zeroize::Zeroizing;

/// The value of a key. It is wiped when the last copy goes, and nothing that prints it shows it.
#[derive(Clone)]
pub struct Secret(Arc<Zeroizing<String>>);

impl Secret {
	pub fn new(value: impl Into<Zeroizing<String>>) -> Self {
		Self(Arc::new(value.into()))
	}

	/// The value itself. What is made of it has to be wiped too.
	pub(crate) fn reveal(&self) -> &str {
		&self.0
	}
}

impl fmt::Debug for Secret {
	fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
		out.write_str("Secret")
	}
}

/// Whether they are the same one, and not whether they say the same: that would be a way to guess it.
impl PartialEq for Secret {
	fn eq(&self, other: &Self) -> bool {
		Arc::ptr_eq(&self.0, &other.0)
	}
}

/// How the person gives a value from another computer of theirs. It is said where it is meant, and
/// [`Secret`] by itself can't be written, so that nothing that has one travels without a thought.
pub(super) mod given {
	use serde::{Deserialize, Deserializer, Serialize, Serializer};

	use super::Secret;

	pub fn serialize<S: Serializer>(value: &Secret, to: S) -> Result<S::Ok, S::Error> {
		value.reveal().serialize(to)
	}

	pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Secret, D::Error> {
		String::deserialize(from).map(Secret::new)
	}
}

pub(super) mod maybe_given {
	use serde::{Deserialize, Deserializer, Serialize, Serializer};

	use super::Secret;

	pub fn serialize<S: Serializer>(value: &Option<Secret>, to: S) -> Result<S::Ok, S::Error> {
		value.as_ref().map(Secret::reveal).serialize(to)
	}

	pub fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<Option<Secret>, D::Error> {
		Ok(Option::<String>::deserialize(from)?.map(Secret::new))
	}
}
