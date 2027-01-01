//! What Codex starts with when a [`Judge`](super::Judge) looks at what it does.
//!
//! It asks before each command and each change of a file only when its approvals are `untrusted`,
//! its own sandbox is left to who started it, and no rule says otherwise. What it does without
//! asking in any case is off.

use std::{fs, io::Read, os::unix::fs::OpenOptionsExt, path::Path, process::Command};

use serde_json::{Map, Value, json};

/// The mode where it asks for everything because the wall is its sandbox: one inside another can't be
/// put up.
pub(super) const ASKS: &str = "external-sandbox";

/// What holds in every session, as it is written in `config.toml`.
const ALWAYS: &[(&str, &str)] = &[
	("approval_policy", r#""untrusted""#),
	("approvals_reviewer", r#""user""#),
	// Such a shell begins with files that the agent can write.
	("allow_login_shell", "false"),
	// Not in the keychain of the system, which nobody can open from inside.
	("cli_auth_credentials_store", r#""file""#),
	("notify", "[]"),
	("skills.bundled.enabled", "false"),
	// They run programs by themselves, and can say yes for the person.
	("features.hooks", "false"),
	// With one, it could write in a program that is already running, which is not asked.
	("features.unified_exec_tty", "false"),
	// It reads any file without asking.
	("features.view_image", "false"),
	// Tools of others, some of which say by themselves that they are harmless.
	("features.apps", "false"),
	("features.plugins", "false"),
	("features.remote_plugin", "false"),
	("features.plugin_sharing", "false"),
	("features.tool_suggest", "false"),
	("features.skill_mcp_dependency_install", "false"),
	("features.browser_use", "false"),
	("features.browser_use_external", "false"),
	("features.browser_use_full_cdp_access", "false"),
	("features.computer_use", "false"),
	("features.image_generation", "false"),
	// It would work without anybody telling it to, and remember one project in another.
	("features.goals", "false"),
	("features.memories", "false"),
];

/// The same, for the folder of its account: what it reads before there is a session.
pub(super) fn config_file() -> String {
	let mut text = String::from("# Astreo writes this file each time a task starts.\n");
	for (key, value) in ALWAYS {
		text.extend([key, " = ", value, "\n"]);
	}
	text
}

/// Puts in the command what wins over anything that is written in its folder or in the project.
pub(super) fn guard(command: &mut Command, folder: &Path, searches: bool) {
	command
		.env("CODEX_CONFIG", session(folder, searches).to_string())
		.env("CODEX_ACP_EXTERNAL_SANDBOX", "true")
		.env("INITIAL_AGENT_MODE", ASKS)
		// A guess of what the person will say next, which nobody would see.
		.env("CODEX_ACP_PROMPT_SUGGESTIONS", "false");
}

fn session(folder: &Path, searches: bool) -> Value {
	let mut config = Map::new();
	for (key, value) in ALWAYS {
		let value = serde_json::from_str(value).expect("they are written above");
		put(&mut config, key, value);
	}
	// Its company searches for it, and nobody is asked. Without opening pages, whose address could
	// take something out.
	let search = if searches { "cached" } else { "disabled" };
	config.insert("web_search".into(), search.into());
	// From a folder that is trusted it takes settings, hooks, tools and commands that are not asked.
	let mut projects = Map::new();
	for place in [Some(folder.to_owned()), folder.canonicalize().ok()] {
		if let Some(place) = place.as_deref().and_then(Path::to_str) {
			projects.insert(place.into(), json!({ "trust_level": "untrusted" }));
		}
	}
	config.insert("projects".into(), projects.into());
	let says = instructions(folder);
	if !says.is_empty() {
		config.insert("developer_instructions".into(), says.into());
	}
	config.into()
}

fn put(config: &mut Map<String, Value>, key: &str, value: Value) {
	match key.split_once('.') {
		None => _ = config.insert(key.into(), value),
		Some((table, rest)) => {
			let table = config.entry(table).or_insert_with(|| json!({}));
			if let Some(table) = table.as_object_mut() {
				put(table, rest, value);
			}
		}
	}
}

/// As much as Codex itself would take.
const LONGEST: u64 = 32 * 1024;

/// What the project tells agents. Codex doesn't read it in a folder that is not trusted.
fn instructions(folder: &Path) -> String {
	let root = folder
		.ancestors()
		.find(|place| place.join(".git").exists())
		.unwrap_or(folder);
	let mut places: Vec<_> = folder
		.ancestors()
		.take_while(|place| place.starts_with(root))
		.collect();
	places.reverse();
	let mut left = LONGEST;
	let mut all = String::new();
	for place in places {
		let found = ["AGENTS.override.md", "AGENTS.md"]
			.iter()
			.find_map(|name| read(&place.join(name), root, left));
		if let Some(text) = found.filter(|text| !text.trim().is_empty()) {
			left -= text.len() as u64;
			let inside = place.strip_prefix(root).unwrap_or(Path::new(""));
			let name = Path::new(".").join(inside).join("AGENTS.md");
			all.push_str(&format!("# {}\n\n{}\n\n", name.display(), text.trim()));
		}
	}
	if !all.is_empty() {
		all.insert_str(0, "What this project says to who works on it:\n\n");
	}
	all
}

/// A file of the project, which can hold links to what is outside.
fn read(file: &Path, root: &Path, most: u64) -> Option<String> {
	let real = file.canonicalize().ok()?;
	if !real.starts_with(root.canonicalize().ok()?) {
		return None;
	}
	// Not to follow a link put there since it was looked at, nor to wait on a pipe.
	let file = fs::OpenOptions::new()
		.read(true)
		.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
		.open(real)
		.ok()?;
	if !file.metadata().ok()?.is_file() {
		return None;
	}
	let mut bytes = Vec::new();
	file.take(most).read_to_end(&mut bytes).ok()?;
	// The cut can fall in the middle of a letter.
	let valid = match std::str::from_utf8(&bytes) {
		Ok(text) => text.len(),
		Err(error) => error.valid_up_to(),
	};
	bytes.truncate(valid);
	String::from_utf8(bytes).ok()
}

/// What the person wrote, as it is given to Codex. Its own `/review` works without asking for
/// anything, so Codex gets it as words.
pub(super) fn words(text: &str) -> &str {
	let bare = text.trim();
	match bare.strip_prefix('/').map(str::trim_start) {
		Some(command) if command.to_lowercase().starts_with("review") => command,
		_ => text,
	}
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;

	#[test]
	fn the_file_says_the_same_as_the_session() {
		let folder = tempfile::tempdir().unwrap();
		let file: Value = toml::from_str(&config_file()).unwrap();
		let session = session(folder.path(), false);
		for (key, value) in file.as_object().unwrap() {
			assert_eq!(session[key], *value, "{key}");
		}
		assert_eq!(session["approval_policy"], "untrusted");
		assert_eq!(session["features"]["hooks"], false);
		assert_eq!(session["web_search"], "disabled");
	}

	#[test]
	fn the_project_is_never_trusted() {
		let folder = tempfile::tempdir().unwrap();
		let real = folder.path().canonicalize().unwrap();
		let session = session(folder.path(), true);
		for place in [folder.path(), &real] {
			let project = &session["projects"][place.to_str().unwrap()];
			assert_eq!(project["trust_level"], "untrusted");
		}
		assert_eq!(session["web_search"], "cached");
	}

	#[test]
	fn what_the_project_says_goes_from_the_root_to_the_folder() {
		let folder = tempfile::tempdir().unwrap();
		let outside = tempfile::tempdir().unwrap();
		let root = folder.path().join("copy");
		let app = root.join("apps/web");
		fs::create_dir_all(&app).unwrap();
		fs::create_dir(root.join(".git")).unwrap();
		assert_eq!(instructions(&app), "");

		fs::write(root.join("AGENTS.md"), "Use tabs.").unwrap();
		fs::write(app.join("AGENTS.md"), "not this one").unwrap();
		fs::write(app.join("AGENTS.override.md"), "No classes.").unwrap();
		let said = instructions(&app);
		assert!(said.find("Use tabs.").unwrap() < said.find("No classes.").unwrap());
		assert!(!said.contains("not this one"));

		fs::write(outside.path().join("key"), "fake-key").unwrap();
		fs::remove_file(root.join("AGENTS.md")).unwrap();
		symlink(outside.path().join("key"), root.join("AGENTS.md")).unwrap();
		assert!(!instructions(&app).contains("fake-key"));
	}

	#[test]
	fn its_own_review_is_only_words() {
		assert_eq!(words("/review"), "review");
		assert_eq!(words(" / Review-branch main"), "Review-branch main");
		assert_eq!(words("/compact"), "/compact");
		assert_eq!(words("  look at /review"), "  look at /review");
	}
}
