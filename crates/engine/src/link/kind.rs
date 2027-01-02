//! An [`ErrorKind`] as it travels. The library doesn't say how to write one.

use std::io::ErrorKind;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Those that a person is told of apart. What is not here arrives as [`ErrorKind::Other`].
const KNOWN: [ErrorKind; 15] = [
	ErrorKind::NotFound,
	ErrorKind::PermissionDenied,
	ErrorKind::AlreadyExists,
	ErrorKind::InvalidInput,
	ErrorKind::InvalidData,
	ErrorKind::TimedOut,
	ErrorKind::Interrupted,
	ErrorKind::BrokenPipe,
	ErrorKind::UnexpectedEof,
	ErrorKind::NotADirectory,
	ErrorKind::IsADirectory,
	ErrorKind::ReadOnlyFilesystem,
	ErrorKind::StorageFull,
	ErrorKind::ResourceBusy,
	ErrorKind::ArgumentListTooLong,
];

pub(crate) fn serialize<S: Serializer>(kind: &ErrorKind, to: S) -> Result<S::Ok, S::Error> {
	let number = KNOWN.iter().position(|known| known == kind);
	(number.unwrap_or(KNOWN.len()) as u8).serialize(to)
}

pub(crate) fn deserialize<'a, D: Deserializer<'a>>(from: D) -> Result<ErrorKind, D::Error> {
	let number = u8::deserialize(from)?;
	Ok((KNOWN.get(usize::from(number)).copied()).unwrap_or(ErrorKind::Other))
}
