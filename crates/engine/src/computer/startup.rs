//! Opening Astreo with the computer: a file where each system looks when the person signs in.

use std::{
	env, fs, io,
	path::{Path, PathBuf},
};

use super::ComputerFailure;
use crate::{Update, engine::State};

/// There is none when this Astreo is not one that is installed.
pub(super) fn is_on() -> Option<bool> {
	let (file, _) = place()?;
	Some(file.exists())
}

/// The file, and what it says.
fn place() -> Option<(PathBuf, String)> {
	let program = env::current_exe().ok()?;
	let home = env::home_dir().filter(|home| home.is_absolute())?;
	system::place(&program, &home)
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
				set(&file, &content, on)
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
	use std::path::{Path, PathBuf};

	const NAME: &str = "app.astreo.Astreo";

	pub(super) fn place(program: &Path, home: &Path) -> Option<(PathBuf, String)> {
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
		let content = format!(
			r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{NAME}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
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
	use std::path::{Path, PathBuf};

	pub(super) fn place(program: &Path, home: &Path) -> Option<(PathBuf, String)> {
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
			system::place(Path::new("/code/target/debug/astreo"), home),
			None
		);
		let program = Path::new("/Applications/Astreo & co.app/Contents/MacOS/astreo");
		let (file, content) = system::place(program, home).unwrap();
		assert!(file.starts_with("/home/Library/LaunchAgents"));
		assert!(
			content.contains(
				"<string>/Applications/Astreo &amp; co.app/Contents/MacOS/astreo</string>"
			)
		);
	}
}
