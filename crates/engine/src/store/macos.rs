use std::{ffi::OsString, path::PathBuf};

pub(super) fn data_folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
	let home = PathBuf::from(variable("HOME")?);
	home.is_absolute()
		.then(|| home.join("Library/Application Support/Astreo"))
}
