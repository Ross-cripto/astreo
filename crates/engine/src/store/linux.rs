use std::{ffi::OsString, path::PathBuf};

pub(super) fn data_folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
	// The XDG specification says a relative path there is to be ignored.
	let absolute = |name| {
		variable(name)
			.map(PathBuf::from)
			.filter(|path| path.is_absolute())
	};
	let data = absolute("XDG_DATA_HOME")
		.or_else(|| absolute("HOME").map(|home| home.join(".local/share")))?;
	Some(data.join("astreo"))
}
