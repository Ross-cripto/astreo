//! What a project is made of.

use std::{collections::HashMap, fs, path::Path, time::SystemTime};

use serde_json::Value;

use super::{Content, Error, History, Tree, history, read_file, summary::generated};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Makeup {
	pub files: usize,
	/// The one with most first. Only code: not data nor prose.
	pub languages: Vec<Language>,
	pub scripts: Vec<Script>,
	/// When the last commit was made.
	pub last_activity: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Language {
	pub name: &'static str,
	pub bytes: u64,
	/// From 0 to 1, of all the code.
	pub share: f32,
}

/// Something the project says it can run. Its words are data of others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
	pub name: String,
	/// What it runs, if the file says it in one line.
	pub command: String,
	/// The file that names it.
	pub from: &'static str,
}

const LANGUAGES: &[(&str, &[&str])] = &[
	("TypeScript", &["ts", "tsx", "mts", "cts"]),
	("JavaScript", &["js", "jsx", "mjs", "cjs"]),
	("Rust", &["rs"]),
	("Python", &["py", "pyi"]),
	("Go", &["go"]),
	("Java", &["java"]),
	("Kotlin", &["kt", "kts"]),
	("Swift", &["swift"]),
	("C", &["c", "h"]),
	("C++", &["cpp", "cc", "cxx", "hpp", "hh"]),
	("C#", &["cs"]),
	("Objective-C", &["m", "mm"]),
	("Ruby", &["rb"]),
	("PHP", &["php"]),
	("Dart", &["dart"]),
	("Elixir", &["ex", "exs"]),
	("Scala", &["scala"]),
	("Haskell", &["hs"]),
	("Lua", &["lua"]),
	("Zig", &["zig"]),
	("Shell", &["sh", "bash", "zsh", "fish"]),
	("SQL", &["sql"]),
	("HTML", &["html", "htm"]),
	("CSS", &["css", "scss", "sass", "less"]),
	("Vue", &["vue"]),
	("Svelte", &["svelte"]),
	("Astro", &["astro"]),
];

/// Code of others that is kept in the project.
const OF_OTHERS: &[&str] = &["vendor", "node_modules", "third_party", "dist"];

pub fn makeup(folder: &Path) -> Result<Makeup, Error> {
	let tree = Tree::read(folder, None)?;
	let by_extension: HashMap<&str, &'static str> = LANGUAGES
		.iter()
		.flat_map(|(name, extensions)| extensions.iter().map(|extension| (*extension, *name)))
		.collect();
	let mut bytes: HashMap<&'static str, u64> = HashMap::new();
	for path in tree.files() {
		let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
		if generated(path) || folders.split('/').any(|part| OF_OTHERS.contains(&part)) {
			continue;
		}
		let Some(language) = name
			.rsplit_once('.')
			.and_then(|(_, extension)| by_extension.get(extension.to_ascii_lowercase().as_str()))
		else {
			continue;
		};
		if let Ok(about) = fs::symlink_metadata(folder.join(path))
			&& about.is_file()
		{
			*bytes.entry(language).or_default() += about.len();
		}
	}
	let all: u64 = bytes.values().sum();
	let mut languages: Vec<Language> = bytes
		.into_iter()
		.filter(|(_, bytes)| *bytes > 0)
		.map(|(name, bytes)| Language {
			name,
			bytes,
			share: (bytes as f64 / all as f64) as f32,
		})
		.collect();
	languages.sort_by(|one, other| other.bytes.cmp(&one.bytes).then(one.name.cmp(other.name)));
	let last = history(folder, History::default(), None, 1)?;
	Ok(Makeup {
		files: tree.len(),
		languages,
		scripts: scripts(folder),
		last_activity: last.commits.first().map(|commit| commit.when),
	})
}

/// Those the files at the top of the project name. A file that cannot be read names none.
fn scripts(folder: &Path) -> Vec<Script> {
	let text = |name: &str| match read_file(folder, None, name) {
		Ok(Content::Text { text, .. }) => Some(text),
		_ => None,
	};
	let mut scripts = Vec::new();
	for (file, key) in [
		("package.json", "scripts"),
		("composer.json", "scripts"),
		("deno.json", "tasks"),
	] {
		let parsed = text(file).and_then(|text| serde_json::from_str::<Value>(&text).ok());
		let Some(named) = parsed.as_ref().and_then(|parsed| parsed[key].as_object()) else {
			continue;
		};
		scripts.extend(named.iter().map(|(name, command)| Script {
			name: name.clone(),
			command: command.as_str().unwrap_or_default().to_owned(),
			from: file,
		}));
	}
	for file in ["Makefile", "justfile"] {
		let Some(text) = text(file) else { continue };
		for line in text.lines() {
			let Some((name, rest)) = line.split_once(':') else {
				continue;
			};
			let name = match file {
				// A recipe of just can take arguments.
				"justfile" => name.split(' ').next().unwrap_or_default(),
				_ => name,
			};
			let named = name.starts_with(|first: char| first.is_ascii_alphanumeric())
				&& name
					.chars()
					.all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
				&& !rest.starts_with('=');
			if named && !scripts.iter().any(|known| known.name == name && known.from == file) {
				scripts.push(Script {
					name: name.to_owned(),
					command: String::new(),
					from: file,
				});
			}
		}
	}
	scripts
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	#[test]
	fn it_says_its_languages_and_what_it_can_run() {
		let project = Folder::repository();
		project.write("src/a.ts", "x".repeat(30));
		project.write("b.CSS", "x".repeat(10));
		project.write("vendor/c.js", "x".repeat(100));
		project.write("README.md", "x".repeat(100));
		project.write("package.json", r#"{"scripts":{"test":"vitest"}}"#);
		project.write("Makefile", "CC := cc\n.PHONY: all\nbuild: src\n\techo: no\n");
		project.commit("one");
		let makeup = makeup(project.path()).unwrap();
		let shares: Vec<_> = makeup
			.languages
			.iter()
			.map(|language| (language.name, language.share))
			.collect();
		assert_eq!(shares, [("TypeScript", 0.75), ("CSS", 0.25)]);
		let scripts: Vec<_> = makeup
			.scripts
			.iter()
			.map(|script| (script.name.as_str(), script.command.as_str()))
			.collect();
		assert_eq!(scripts, [("test", "vitest"), ("build", "")]);
		assert!(makeup.last_activity.is_some());
	}
}
