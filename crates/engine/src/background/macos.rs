use std::{fs, path::Path, process::Command, time::Duration};

use crate::computer::run;

const MOST_TIME: Duration = Duration::from_secs(30);

/// Asks the system to open what Astreo can't, as the HEIC photos of an iPhone or those of a camera.
pub(super) fn to_jpeg(path: &Path, temporary: &Path, longest: u32) -> Option<Vec<u8>> {
	let path = fs::canonicalize(path).ok()?;
	let mut command = Command::new("/usr/bin/sips");
	command
		.args(["--setProperty", "format", "jpeg"])
		.args(["--setProperty", "formatOptions", "92"])
		.args(["--resampleHeightWidthMax", &(longest * 2).to_string()])
		.args([
			"--matchTo",
			"/System/Library/ColorSync/Profiles/sRGB Profile.icc",
		])
		.arg(&path)
		.arg("--out")
		.arg(temporary);
	let done = run(&mut command, None, MOST_TIME);
	let bytes = done
		.is_ok_and(|output| output.status.success())
		.then(|| fs::read(temporary).ok())
		.flatten();
	fs::remove_file(temporary).ok();
	bytes
}
