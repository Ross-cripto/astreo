use std::path::Path;

/// No program that every Linux has opens what Astreo can't.
pub(super) fn to_jpeg(_: &Path, _: &Path, _: u32) -> Option<Vec<u8>> {
	None
}
