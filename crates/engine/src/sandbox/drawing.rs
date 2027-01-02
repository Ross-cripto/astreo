//! The wall of what draws a PDF. The file is of an agent and a PDF is a known way in, so the program
//! that reads it can read that file, write in one folder and nothing else: no network, nothing of the
//! person, no other programs, and it is stopped when it takes too long or too much memory. If the wall
//! can't be put up, nothing is drawn.

use std::{
	io,
	os::unix::process::CommandExt,
	path::Path,
	process::{Child, Command, Stdio},
	thread,
	time::{Duration, Instant},
};

use crate::computer::{Apart, leave_no_memory};

const TIME: Duration = Duration::from_secs(10);
const MEMORY: u64 = 1 << 30;
/// The longest file it can write.
const FILE: u64 = 64 << 20;

/// The first `pages` pages of `file` as PNG pictures in `folder`, named `page-<number>.png`, with
/// their longest side of `side` pixels. The folder is only for this, and `file` can be inside.
pub(crate) fn draw_pdf(file: &Path, folder: &Path, side: u32, pages: u32) -> io::Result<()> {
	let (file, folder) = (file.canonicalize()?, folder.canonicalize()?);
	let mut command = drawer(&file, &folder, side, pages)?;
	command
		.env_clear()
		.env("HOME", &folder)
		.env("TMPDIR", &folder)
		.current_dir("/")
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null());
	limit(&mut command);
	let mut child = command.apart().spawn()?;
	let began = Instant::now();
	loop {
		if let Some(status) = child.try_wait()? {
			return match status.success() {
				true => Ok(()),
				false => Err(io::ErrorKind::InvalidData.into()),
			};
		}
		if began.elapsed() > TIME || too_big(&child) {
			child.kill()?;
			child.wait()?;
			return Err(io::ErrorKind::TimedOut.into());
		}
		thread::sleep(Duration::from_millis(10));
	}
}

/// What CoreGraphics needs, which was found by taking away. The three names of `/System` are only
/// looked at, not listed: without them the language of the script is not found.
#[cfg(target_os = "macos")]
const PROFILE: &str = r#"(version 1)
(deny default)
(deny process-info* nvram* iokit-get-properties iokit-open* darwin-notification-post)
(allow process-info* (target self))
(allow process-exec* (literal "/usr/bin/osascript"))
(allow file-read* file-test-existence file-map-executable
	(literal "/") (literal "/usr/bin/osascript") (subpath "/usr/lib") (subpath "/usr/share")
	(subpath "/System/Library") (subpath "/System/Cryptexes") (subpath "/System/Volumes/Preboot/Cryptexes")
	(subpath "/Library/Fonts") (subpath "/private/var/db/timezone")
	(literal "/dev/null") (literal "/dev/random") (literal "/dev/urandom"))
(allow file-read-metadata
	(literal "/System") (literal "/System/Volumes") (literal "/System/Volumes/Data")
	(path-ancestors (param "FOLDER")))
(allow sysctl-read (sysctl-name-prefix "hw.") (sysctl-name "kern.argmax") (sysctl-name "kern.maxfilesperproc")
	(sysctl-name "kern.osproductversion") (sysctl-name "kern.osrelease") (sysctl-name "kern.ostype")
	(sysctl-name "kern.osvariant_status") (sysctl-name "kern.osversion") (sysctl-name "kern.secure_kernel")
	(sysctl-name "kern.version"))
(allow file-read* (literal (param "SCRIPT")) (literal (param "FILE")))
(allow file-read* file-write* (subpath (param "FOLDER")))
(allow file-write-data (literal "/dev/null"))
"#;

/// Quick Look can't be used: it puts up a wall of its own, which the system refuses inside another.
#[cfg(target_os = "macos")]
fn drawer(file: &Path, folder: &Path, side: u32, pages: u32) -> io::Result<Command> {
	use std::ffi::OsString;

	let script = folder.join("draw.js");
	std::fs::write(&script, include_str!("drawing.js"))?;
	let mut command = Command::new("/usr/bin/sandbox-exec");
	command.arg("-p").arg(PROFILE);
	for (name, path) in [("SCRIPT", &*script), ("FILE", file), ("FOLDER", folder)] {
		let mut value = OsString::from(format!("{name}="));
		value.push(path);
		command.arg("-D").arg(value);
	}
	command.args(["/usr/bin/osascript", "-l", "JavaScript"]);
	command.arg(&script).arg(file).arg(folder);
	command.args([side.to_string(), pages.to_string()]);
	Ok(command)
}

#[cfg(target_os = "linux")]
fn drawer(file: &Path, folder: &Path, side: u32, pages: u32) -> io::Result<Command> {
	let missing = |_| io::Error::from(io::ErrorKind::NotFound);
	let bwrap = super::linux::tool("bwrap").map_err(missing)?;
	let program = super::linux::tool("pdftoppm").map_err(missing)?;
	let mut command = Command::new(bwrap);
	command.args([
		"--unshare-all",
		"--die-with-parent",
		"--new-session",
		"--cap-drop",
		"ALL",
		"--proc",
		"/proc",
		"--dev",
		"/dev",
		"--tmpfs",
		"/tmp",
	]);
	for system in [
		"/usr",
		"/bin",
		"/lib",
		"/lib64",
		"/etc/fonts",
		"/etc/ld.so.cache",
		"/etc/alternatives",
		"/var/cache/fontconfig",
		"/nix/store",
		"/run/current-system/sw",
	] {
		command.args(["--ro-bind-try", system, system]);
	}
	// The folder first: the file can be inside it.
	command.arg("--bind").arg(folder).arg(folder);
	command.arg("--ro-bind").arg(file).arg(file);
	command.arg(program);
	command.args(["-png", "-f", "1", "-l", &pages.to_string()]);
	command.args(["-scale-to", &side.to_string()]);
	command.arg(file).arg(folder.join("page"));
	Ok(command)
}

/// What the system itself keeps. macOS takes no limit of memory: it is looked at while it runs.
fn limit(command: &mut Command) {
	let limits = [
		#[cfg(target_os = "linux")]
		(libc::RLIMIT_AS, MEMORY),
		(libc::RLIMIT_CPU, TIME.as_secs()),
		(libc::RLIMIT_FSIZE, FILE),
		(libc::RLIMIT_CORE, 0),
	];
	// SAFETY: it runs between `fork` and `exec`, and only makes calls to the system.
	unsafe {
		command.pre_exec(move || {
			for (what, most) in limits {
				let mut limit: libc::rlimit = std::mem::zeroed();
				if libc::getrlimit(what, &mut limit) == -1 {
					return Err(io::Error::last_os_error());
				}
				limit.rlim_max = limit.rlim_max.min(most);
				limit.rlim_cur = limit.rlim_max;
				if libc::setrlimit(what, &limit) == -1 {
					return Err(io::Error::last_os_error());
				}
			}
			leave_no_memory()
		});
	}
}

#[cfg(target_os = "macos")]
fn too_big(child: &Child) -> bool {
	super::macos::memory_of(child.id() as libc::pid_t) > MEMORY
}

#[cfg(target_os = "linux")]
fn too_big(_: &Child) -> bool {
	false
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
	use super::*;

	/// A script in the place of the one that draws, to see what the wall leaves it.
	fn behind(folder: &Path, file: &Path, script: &str, arguments: &[&Path]) -> String {
		let drawer = drawer(file, folder, 10, 1).unwrap();
		std::fs::write(folder.join("draw.js"), script).unwrap();
		let mut command = Command::new(drawer.get_program());
		let until_script = drawer.get_args().take_while(|it| *it != "JavaScript");
		command.args(until_script).arg("JavaScript");
		command.arg(folder.join("draw.js")).args(arguments);
		let done = command.env_clear().current_dir("/").output().unwrap();
		String::from_utf8_lossy(&done.stdout).trim().to_owned()
	}

	#[test]
	fn what_draws_reads_its_file_and_nothing_else() {
		let outside = tempfile::tempdir().unwrap();
		let folder = tempfile::tempdir().unwrap();
		let real = folder.path().canonicalize().unwrap();
		let secret = outside.path().canonicalize().unwrap().join("secret");
		let file = real.join("page.pdf");
		for path in [&secret, &file] {
			std::fs::write(path, "words").unwrap();
		}
		let script = "ObjC.import('Foundation'); function run(argv) { return argv.map(path => \
			$.NSData.dataWithContentsOfFile(path).isNil() ? 'shut' : 'open').join(' ') }";
		assert_eq!(behind(&real, &file, script, &[&file, &secret]), "open shut");
	}
}
