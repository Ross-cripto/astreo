//! The variables inside a wall, made from nothing. Those of the person have tokens in them.

use std::{
	collections::BTreeMap,
	ffi::{OsStr, OsString},
	path::{Path, PathBuf},
};

/// The only ones that come from the person: how they read and write, and what they are called.
const KEPT: &[&str] = &[
	"LANG",
	"LC_ALL",
	"LC_CTYPE",
	"LC_COLLATE",
	"LC_MESSAGES",
	"LC_MONETARY",
	"LC_NUMERIC",
	"LC_TIME",
	"TZ",
	"USER",
	"LOGNAME",
];

/// What the variables have to say.
pub(super) struct Inside<'a> {
	pub home: &'a Path,
	pub temporary: &'a Path,
	pub path: &'a [PathBuf],
	pub shell: &'a str,
	/// Where the proxy listens, in this computer as the task sees it.
	pub proxy: u16,
	/// The hosts that the task reaches without the proxy.
	pub direct: &'a str,
	/// The ports that the task can use for anything.
	pub ports: &'a [u16],
	/// git runs nothing that the repository or a folder in it says.
	pub plain_git: bool,
}

pub(super) fn build(
	inside: &Inside,
	person: impl Fn(&str) -> Option<OsString>,
) -> BTreeMap<OsString, OsString> {
	let mut out = BTreeMap::new();
	let mut set =
		|name: &str, value: &dyn AsRef<OsStr>| out.insert(name.into(), value.as_ref().to_owned());

	for name in KEPT {
		if let Some(value) = person(name) {
			set(name, &value);
		}
	}
	// An app that was not opened from a terminal has none, and without them letters with accents break.
	if ["LANG", "LC_ALL", "LC_CTYPE"]
		.iter()
		.all(|name| person(name).is_none())
	{
		set(
			"LANG",
			&if cfg!(target_os = "macos") {
				"en_US.UTF-8"
			} else {
				"C.UTF-8"
			},
		);
	}

	set("HOME", &inside.home);
	set("SHELL", &inside.shell);
	// It can only fail with a folder that has `:` in its name, and those can't be in a `PATH` at all.
	let path = inside
		.path
		.iter()
		.filter(|folder| !folder.as_os_str().as_encoded_bytes().contains(&b':'));
	set("PATH", &std::env::join_paths(path).unwrap_or_default());
	// Claude Code goes to `/tmp` whatever `TMPDIR` says.
	for name in ["TMPDIR", "TMP", "TEMP", "CLAUDE_CODE_TMPDIR"] {
		set(name, &inside.temporary);
	}

	let proxy = format!("http://127.0.0.1:{}", inside.proxy);
	for name in [
		"HTTP_PROXY",
		"HTTPS_PROXY",
		"ALL_PROXY",
		"http_proxy",
		"https_proxy",
		"all_proxy",
	] {
		set(name, &proxy);
	}
	set("NO_PROXY", &inside.direct);
	set("no_proxy", &inside.direct);
	// These don't read the ones above, or not without being told.
	set("NODE_USE_ENV_PROXY", &"1");
	set("YARN_HTTP_PROXY", &proxy);
	set("YARN_HTTPS_PROXY", &proxy);
	let java = ["http", "https"].map(|kind| {
		format!(
			"-D{kind}.proxyHost=127.0.0.1 -D{kind}.proxyPort={}",
			inside.proxy
		)
	});
	// Without the first one it goes to 127.0.0.1 by IPv6, and the wall has no door there.
	let java = java.join(" ");
	set(
		"JAVA_TOOL_OPTIONS",
		&format!("-Djava.net.preferIPv4Stack=true {java}"),
	);
	set(
		"ASTREO_PORTS",
		&inside
			.ports
			.iter()
			.map(u16::to_string)
			.collect::<Vec<_>>()
			.join(","),
	);

	// What git can't do from here: clean the shared repository, sign, or ask for a password.
	let mut git = vec![
		("gc.auto", "0"),
		("maintenance.auto", "false"),
		("commit.gpgSign", "false"),
		("tag.gpgSign", "false"),
		("credential.helper", ""),
	];
	if inside.plain_git {
		git.extend([
			("core.hooksPath", "/dev/null"),
			("core.fsmonitor", "false"),
			// It would ask the repository that each one has, with the settings that are in it.
			("diff.ignoreSubmodules", "all"),
			("submodule.recurse", "false"),
		]);
	}
	set("GIT_TERMINAL_PROMPT", &"0");
	set("GIT_CONFIG_COUNT", &git.len().to_string());
	for (index, (name, value)) in git.iter().enumerate() {
		set(&format!("GIT_CONFIG_KEY_{index}"), name);
		set(&format!("GIT_CONFIG_VALUE_{index}"), value);
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nothing_of_the_person_gets_in_but_their_language() {
		let inside = Inside {
			home: Path::new("/private/home"),
			temporary: Path::new("/tmp/x"),
			path: &["/a".into(), "/b:c".into(), "/usr/bin".into()],
			shell: "/bin/sh",
			proxy: 4000,
			direct: "",
			ports: &[1, 2],
			plain_git: false,
		};
		// A person whose every variable is a secret, except the two that they set for themselves.
		let out = build(&inside, |name| {
			Some(if name == "LANG" {
				"es_ES.UTF-8".into()
			} else {
				format!("secret {name}").into()
			})
		});
		let get = |name: &str| {
			out.get(OsStr::new(name))
				.and_then(|value| value.to_str())
				.unwrap_or_default()
		};
		assert_eq!(get("LANG"), "es_ES.UTF-8");
		assert_eq!(get("PATH"), "/a:/usr/bin");
		assert_eq!(get("HOME"), "/private/home");
		assert_eq!(get("ASTREO_PORTS"), "1,2");
		let from_person = out
			.iter()
			.filter(|(_, value)| value.to_string_lossy().starts_with("secret"));
		assert!(
			from_person
				.into_iter()
				.all(|(name, _)| KEPT.iter().any(|kept| name == kept))
		);
		assert!(!out.contains_key(OsStr::new("ANTHROPIC_API_KEY")));
	}
}
