use std::{
	env,
	ffi::OsString,
	fs,
	path::{Path, PathBuf},
	process::Command,
	time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::account::Account;
use crate::{Agent, computer::run};

/// An agent of this computer that Astreo can work with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
	pub agent: Agent,
	pub program: PathBuf,
	pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
	/// With the plan it says the person has, in its own words ("max", "pro").
	In {
		plan: Option<String>,
	},
	Out,
	/// It did not say. Starting a session will tell.
	Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindError {
	Missing,
	TooOld {
		found: String,
		needed: String,
	},
	/// It is there and does not answer.
	Broken {
		program: PathBuf,
	},
	/// Astreo does not know how to work with it yet.
	Unsupported,
}

/// The oldest versions the adapters of [`super::prepare`] work with.
const OLDEST_CLAUDE: &str = "2.1.327";
const OLDEST_CODEX: &str = "0.166.0";

pub(super) const ANSWER: Duration = Duration::from_secs(10);

/// Looks for the agent and asks it who it is. It runs programs: never on the engine's thread.
pub fn find(agent: Agent) -> Result<Installed, FindError> {
	let (name, oldest) = match agent {
		Agent::Claude => ("claude", OLDEST_CLAUDE),
		Agent::Codex => ("codex", OLDEST_CODEX),
		Agent::Cursor => return Err(FindError::Unsupported),
	};
	let mut error = FindError::Missing;
	for program in places(name) {
		let Some(version) = version(&program) else {
			if error == FindError::Missing {
				error = FindError::Broken { program };
			}
			continue;
		};
		if numbers(&version) < numbers(oldest) {
			if !matches!(error, FindError::TooOld { .. }) {
				error = FindError::TooOld {
					found: version,
					needed: oldest.into(),
				};
			}
			continue;
		}
		return Ok(Installed {
			agent,
			program,
			version,
		});
	}
	Err(error)
}

/// There is a program of it, which may be too old or broken. Unlike [`find`], it runs nothing.
pub(crate) fn is_there(agent: Agent) -> bool {
	let name = match agent {
		Agent::Claude => "claude",
		Agent::Codex => "codex",
		Agent::Cursor => return false,
	};
	!places(name).is_empty()
}

/// Every file with that name where programs are put, the likeliest first.
///
/// An app opened from the desktop does not get the `PATH` of the person's terminal, so the folders
/// where the installers leave things are looked at too.
pub(crate) fn places(name: &str) -> Vec<PathBuf> {
	let mut found = Vec::new();
	for folder in folders() {
		let program = folder.join(name);
		if is_program(&program) && !found.contains(&program) {
			found.push(program);
		}
	}
	found
}

/// The `PATH` the person would have in a terminal, near enough: an app opened from the desktop has
/// none of their tools in its own.
pub(crate) fn person_path() -> OsString {
	let folders = folders();
	// A name with a colon can't be in a `PATH`.
	let fits = |folder: &&PathBuf| env::join_paths([folder]).is_ok();
	env::join_paths(folders.iter().filter(fits)).unwrap_or_default()
}

fn folders() -> Vec<PathBuf> {
	let mut folders = Vec::new();
	let home = env::home_dir();
	if let Some(home) = &home {
		folders.push(home.join(".local/bin"));
		folders.push(home.join(".claude/local"));
	}
	folders.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
	folders.extend(
		[
			"/opt/homebrew/bin",
			"/usr/local/bin",
			"/usr/bin",
			"/home/linuxbrew/.linuxbrew/bin",
		]
		.map(PathBuf::from),
	);
	if let Some(home) = &home {
		folders.extend(
			[
				".npm-global/bin",
				".bun/bin",
				".volta/bin",
				".local/share/pnpm",
				"Library/pnpm",
				".local/share/mise/shims",
				".asdf/shims",
			]
			.map(|folder| home.join(folder)),
		);
		folders.extend(newest_first(&home.join(".nvm/versions/node"), "bin"));
		folders.extend(newest_first(
			&home.join(".local/share/fnm/node-versions"),
			"installation/bin",
		));
	}
	folders.retain(|folder| folder.is_absolute());
	folders
}

/// The folders of a version manager, which has one per version.
fn newest_first(versions: &Path, inside: &str) -> Vec<PathBuf> {
	let Ok(entries) = fs::read_dir(versions) else {
		return Vec::new();
	};
	let mut entries: Vec<_> = entries
		.flatten()
		.map(|entry| (numbers(&entry.file_name().to_string_lossy()), entry.path()))
		.collect();
	entries.sort();
	entries
		.into_iter()
		.rev()
		.map(|(_, path)| path.join(inside))
		.collect()
}

fn is_program(path: &Path) -> bool {
	use std::os::unix::fs::PermissionsExt;

	fs::metadata(path).is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

/// What `--version` says, without the name of the program.
pub(super) fn version(program: &Path) -> Option<String> {
	let output = run(ask(program).arg("--version"), None, ANSWER).ok()?;
	let text = String::from_utf8_lossy(&output.stdout);
	let version = text
		.split_whitespace()
		.map(|word| word.trim_start_matches('v'))
		.find(|word| {
			word.starts_with(|first: char| first.is_ascii_digit()) && word.contains('.')
		})?;
	output.status.success().then(|| version.to_owned())
}

/// `2.1.358` and `0.180.0-alpha.2` to something that can be compared.
pub(super) fn numbers(version: &str) -> [u32; 3] {
	let mut numbers = version
		.trim_start_matches('v')
		.split(|other: char| !other.is_ascii_digit())
		.map(|number| number.parse().unwrap_or_default());
	[(); 3].map(|()| numbers.next().unwrap_or_default())
}

/// A program installed with npm is a script of the `node` that is next to it.
pub(crate) fn ask(program: &Path) -> Command {
	let mut command = Command::new(program);
	command.env("PATH", path_with(program.parent()));
	command
}

/// The `PATH` there is, with other folders before it.
pub(super) fn path_with<'a>(folders: impl IntoIterator<Item = &'a Path>) -> OsString {
	let path = env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
	let folders = folders
		.into_iter()
		.map(Path::to_owned)
		.chain(env::split_paths(&path));
	env::join_paths(folders).unwrap_or(path)
}

impl Account {
	/// Whether the person is signed in to it. It runs the program: never on the engine's thread.
	pub fn status(&self, program: &Path) -> SignIn {
		let steps: &[&str] = match self.agent {
			Agent::Claude => &["auth", "status"],
			Agent::Codex => &["login", "status"],
			Agent::Cursor => return SignIn::Unknown,
		};
		// Codex answers with an error, which says nothing of who is signed in.
		if !self.folder.exists() {
			return SignIn::Out;
		}
		let mut command = ask(program);
		let Ok(output) = run(command.args(steps).envs([self.variable()]), None, ANSWER) else {
			return SignIn::Unknown;
		};
		// Claude says the person's email too, and Codex can print a piece of the key: only what is
		// needed is taken, and nothing of what they say is kept.
		if self.agent == Agent::Claude {
			read_claude_status(&output.stdout)
		} else {
			read_codex_status(&String::from_utf8_lossy(
				&[output.stdout, output.stderr].concat(),
			))
		}
	}
}

fn read_claude_status(answer: &[u8]) -> SignIn {
	let Ok(status) = serde_json::from_slice::<Value>(answer) else {
		return SignIn::Unknown;
	};
	match status["loggedIn"].as_bool() {
		Some(true) => SignIn::In {
			plan: status["subscriptionType"].as_str().map(str::to_owned),
		},
		Some(false) => SignIn::Out,
		None => SignIn::Unknown,
	}
}

fn read_codex_status(said: &str) -> SignIn {
	if said.contains("Not logged in") {
		SignIn::Out
	} else if said.contains("Logged in") {
		SignIn::In { plan: None }
	} else {
		SignIn::Unknown
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn versions_are_compared_by_their_numbers() {
		assert!(numbers("2.1.358") > numbers("2.1.99"));
		assert!(numbers("v24.3.0") > numbers("v22.22.1"));
		assert!(numbers("0.166.0-alpha.3") >= numbers("0.166.0"));
		assert_eq!(numbers("3"), [3, 0, 0]);
	}

	#[test]
	fn reads_who_is_signed_in_and_nothing_else() {
		let claude = |answer: &str| read_claude_status(answer.as_bytes());
		assert_eq!(
			claude(r#"{"loggedIn":true,"email":"someone","subscriptionType":"max"}"#),
			SignIn::In {
				plan: Some("max".into())
			},
		);
		assert_eq!(claude(r#"{"loggedIn":false}"#), SignIn::Out);
		assert_eq!(claude("error: unknown command"), SignIn::Unknown);
		assert_eq!(
			read_codex_status("Logged in using ChatGPT\n"),
			SignIn::In { plan: None }
		);
		assert_eq!(read_codex_status("Not logged in\n"), SignIn::Out);
	}

	#[test]
	fn asks_a_program_its_version() {
		use std::os::unix::fs::PermissionsExt;

		let folder = tempfile::tempdir().unwrap();
		let program = folder.path().join("claude");
		fs::write(&program, "#!/bin/sh\necho 'v2.1.358 (Claude Code)'\n").unwrap();
		assert!(!is_program(&program));
		fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
		assert!(is_program(&program));
		assert_eq!(version(&program).as_deref(), Some("2.1.358"));
	}
}
