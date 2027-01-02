//! Opening Astreo with the computer: a file where each system looks when the person signs in.

use std::{
	env, fs, io,
	path::{Path, PathBuf},
};

use super::ComputerFailure;
use crate::{Update, engine::State};

/// How Astreo starts without a window, which is how it starts with the computer too if it runs so.
pub const WITHOUT_WINDOW: &str = "--serve";

/// There is none when this Astreo is not one that is installed.
pub(super) fn is_on() -> Option<bool> {
	let (file, _) = place()?;
	Some(file.exists())
}

/// The file, and what it says.
fn place() -> Option<(PathBuf, String)> {
	let program = env::current_exe().ok()?;
	let home = env::home_dir().filter(|home| home.is_absolute())?;
	let without_window = env::args_os().any(|argument| argument == WITHOUT_WINDOW);
	system::place(&program, &home, without_window)
}

fn set(file: &Path, content: &str, on: bool) -> io::Result<()> {
	if on {
		if let Some(folder) = file.parent() {
			fs::create_dir_all(folder)?;
		}
		fs::write(file, content)
	} else {
		match fs::remove_file(file) {
			Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
			_ => Ok(()),
		}
	}
}

impl State {
	pub(crate) fn start_with_computer(&mut self, on: bool) {
		if self.store.is_none() {
			self.change_computer(|computer| computer.starts = Some(on));
			return;
		}
		self.work(
			"startup",
			move || {
				let (file, content) = place().ok_or(io::ErrorKind::NotFound)?;
				set(&file, &content, on)?;
				system::wanted(&file, on)
			},
			|state, done: io::Result<()>| {
				if let Err(error) = done {
					let detail = error.to_string();
					state.tell(Update::Failed(ComputerFailure::Startup { detail }.into()));
				}
				let starts = is_on();
				state.change_computer(|computer| computer.starts = starts);
			},
		);
	}
}

#[cfg(target_os = "macos")]
mod system {
	use std::{
		io,
		path::{Path, PathBuf},
	};

	use super::WITHOUT_WINDOW;

	const NAME: &str = "app.astreo.Astreo";

	/// The file alone is enough.
	pub(super) fn wanted(_: &Path, _: bool) -> io::Result<()> {
		Ok(())
	}

	pub(super) fn place(
		program: &Path,
		home: &Path,
		without_window: bool,
	) -> Option<(PathBuf, String)> {
		let inside_an_app = program
			.ancestors()
			.any(|folder| folder.extension().is_some_and(|end| end == "app"));
		if !inside_an_app {
			return None;
		}
		let program = program
			.to_str()?
			.replace('&', "&amp;")
			.replace('<', "&lt;")
			.replace('>', "&gt;");
		let (how, kind) = if without_window {
			(
				format!("\n\t\t<string>{WITHOUT_WINDOW}</string>"),
				"Background",
			)
		} else {
			(String::new(), "Interactive")
		};
		let content = format!(
			r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{NAME}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>{how}
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>{kind}</string>
</dict>
</plist>
"#
		);
		Some((
			home.join("Library/LaunchAgents")
				.join(format!("{NAME}.plist")),
			content,
		))
	}
}

#[cfg(not(target_os = "macos"))]
mod system {
	use std::{
		ffi::OsStr,
		fs, io,
		os::unix::fs::symlink,
		path::{Path, PathBuf},
	};

	use super::WITHOUT_WINDOW;

	/// The services of the person that are wanted from the start have a link here, beside their files.
	const WANTED: &str = "default.target.wants";

	/// The system reads the applications of its folder as they are, and the services only if they are
	/// wanted.
	pub(super) fn wanted(file: &Path, on: bool) -> io::Result<()> {
		if file.extension() != Some(OsStr::new("service")) {
			return Ok(());
		}
		let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
			return Ok(());
		};
		let link = folder.join(WANTED).join(name);
		match fs::remove_file(&link) {
			Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
			_ => {}
		}
		if on {
			fs::create_dir_all(folder.join(WANTED))?;
			symlink(file, link)?;
		}
		Ok(())
	}

	pub(super) fn place(
		program: &Path,
		home: &Path,
		without_window: bool,
	) -> Option<(PathBuf, String)> {
		// What cargo builds moves and goes away.
		if cfg!(debug_assertions)
			|| program
				.components()
				.any(|part| part.as_os_str() == "target")
		{
			return None;
		}
		let config = std::env::var_os("XDG_CONFIG_HOME")
			.map(PathBuf::from)
			.filter(|path| path.is_absolute())
			.unwrap_or_else(|| home.join(".config"));
		// An AppImage runs from a folder that is new each time; this says where it really is.
		let program = std::env::var_os("APPIMAGE")
			.map(PathBuf::from)
			.unwrap_or_else(|| program.to_owned());
		if without_window {
			// The applications that start by themselves need a screen, and there may be none.
			let program = (program.to_str()?)
				.replace('\\', r"\\")
				.replace('"', r#"\""#)
				.replace('%', "%%")
				.replace('$', "$$");
			let content = format!(
				"[Unit]\nDescription=Astreo\n\n[Service]\nExecStart=\"{program}\" {WITHOUT_WINDOW}\nRestart=on-failure\n"
			);
			return Some((config.join("systemd/user/astreo.service"), content));
		}
		// The specification asks for two escapes here: one of the text and one of the argument.
		let program = program
			.to_str()?
			.replace('\\', r"\\\\")
			.replace('"', r#"\\""#)
			.replace('`', r"\\`")
			.replace('$', r"\\$")
			.replace('%', "%%");
		let content =
			format!("[Desktop Entry]\nType=Application\nName=Astreo\nExec=\"{program}\"\n");
		Some((config.join("autostart/astreo.desktop"), content))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn is_turned_on_and_off_as_many_times_as_wanted() {
		let home = tempfile::tempdir().unwrap();
		let file = home.path().join("a/b/astreo");
		for _ in 0..2 {
			set(&file, "content", true).unwrap();
			assert_eq!(fs::read_to_string(&file).unwrap(), "content");
		}
		for _ in 0..2 {
			set(&file, "content", false).unwrap();
			assert!(!file.exists());
		}
	}

	#[test]
	#[cfg(target_os = "macos")]
	fn only_an_installed_app_opens_with_the_computer() {
		let home = Path::new("/home");
		assert_eq!(
			system::place(Path::new("/code/target/debug/astreo"), home, false),
			None
		);
		let program = Path::new("/Applications/Astreo & co.app/Contents/MacOS/astreo");
		let (file, content) = system::place(program, home, false).unwrap();
		assert!(file.starts_with("/home/Library/LaunchAgents"));
		assert!(
			content.contains(
				"<string>/Applications/Astreo &amp; co.app/Contents/MacOS/astreo</string>"
			)
		);
		assert!(!content.contains(WITHOUT_WINDOW));
		let (_, content) = system::place(program, home, true).unwrap();
		assert!(content.contains("astreo</string>\n\t\t<string>--serve</string>\n"));
	}
}
