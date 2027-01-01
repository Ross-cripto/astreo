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
