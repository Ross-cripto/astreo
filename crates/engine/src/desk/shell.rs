//! The shell of a terminal: the one the person uses, behind the wall of the task.
//!
//! Their own files for it stay outside, because people keep keys in them. It begins with ours, which
//! nobody inside can change, and then with what the task has in its home.

use std::{
	env,
	ffi::{OsStr, OsString},
	fs, io,
	path::Path,
	process::Command,
	sync::{Mutex, PoisonError},
};

use super::bring::private_folder;
use crate::sandbox::{Enclosure, WallError};

const FILES: [(&str, &str); 4] = [
	(".zshrc", include_str!("shells/.zshrc")),
	("bashrc", include_str!("shells/bashrc")),
	("config.fish", include_str!("shells/config.fish")),
	("shrc", include_str!("shells/shrc")),
];

/// Leaves in `folder` how each shell begins.
pub(super) fn write(folder: &Path) -> io::Result<()> {
	// The walls of two tasks go up at once, and the first time both would write it.
	static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
	let _turn = (ONE_AT_A_TIME.lock()).unwrap_or_else(PoisonError::into_inner);
	private_folder(folder)?;
	for (name, text) in FILES {
		let file = folder.join(name);
		// The shells of other tasks may be reading it.
		if fs::read(&file).is_ok_and(|known| known == text.as_bytes()) {
			continue;
		}
		let fresh = folder.join(format!("{name}.{}.part", std::process::id()));
		fs::write(&fresh, text)?;
		fs::rename(&fresh, &file)?;
	}
	Ok(())
}

/// The person's shell, or the first there is when theirs is not one or is not in the wall.
pub(super) fn command(wall: &Enclosure, folder: &Path, branch: &str) -> Result<Command, WallError> {
	let own = env::var_os("SHELL");
	let own = own.as_deref().map(Path::new).and_then(Path::file_name);
	let others = ["zsh", "bash", "sh"].map(OsStr::new);
	let mut missing = WallError::NoProgram("sh".into());
	for name in own.into_iter().chain(others) {
		match wall.find(Path::new(name)) {
			Ok(program) => {
				let mut command = wall.command(&program, arguments(name, folder))?;
				command
					.env("SHELL", &program)
					.env("ASTREO_BRANCH", branch)
					.env("BASH_SILENCE_DEPRECATION_WARNING", "1");
				match name.to_str() {
					Some("zsh") => command.env("ZDOTDIR", folder),
					Some("fish") => command.env("ASTREO_SHELL", folder.join("config.fish")),
					_ => command.env("ENV", folder.join("shrc")),
				};
				return Ok(command);
			}
			Err(error) => missing = error,
		}
	}
	Err(missing)
}

fn arguments(shell: &OsStr, folder: &Path) -> Vec<OsString> {
	match shell.to_str() {
		Some("bash") => vec!["--rcfile".into(), folder.join("bashrc").into(), "-i".into()],
		Some("fish") => vec![
			"--init-command".into(),
			r#"source "$ASTREO_SHELL""#.into(),
			"-i".into(),
		],
		Some("zsh" | "sh" | "dash" | "ash" | "ksh") => vec!["-i".into()],
		_ => Vec::new(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn two_walls_that_go_up_at_once_find_how_shells_begin() {
		for _ in 0..50 {
			let folder = tempfile::tempdir().unwrap();
			let write = || write(folder.path()).unwrap();
			std::thread::scope(|scope| {
				for _ in 0..4 {
					scope.spawn(write);
				}
			});
		}
	}
}
