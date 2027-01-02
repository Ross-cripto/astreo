//! Knows when a project gets a library that it did not have: by the command that brings it, and by
//! what the file where a project says its libraries has now and did not have before.

use std::{collections::BTreeSet, io::ErrorKind, path::Path};

use serde_json::Value;

use crate::{
	limits::{
		Place,
		programs::{behind, positionals},
		shell::{self, Word},
	},
	untrusted,
};

const LARGEST: u64 = 64 * 1024 * 1024;

/// True when the line asks for a library by its name. What only brings the ones that the project
/// already says is not that.
pub(crate) fn adds(line: &str, place: &Place) -> bool {
	shell::read(line, &place.folder, &place.home)
		.calls
		.iter()
		.any(|call| brings(behind(&call.words)))
}

fn brings(words: &[Word]) -> bool {
	let Some((program, args)) = words.split_first() else {
		return false;
	};
	let name = program.text.rsplit('/').next().unwrap_or_default();
	let plain = positionals(
		args,
		&[
			"-C",
			"--prefix",
			"--dir",
			"--cwd",
			"-w",
			"--workspace",
			"--filter",
			"-F",
			"-r",
			"--requirement",
			"-c",
			"--constraint",
			"-e",
			"--editable",
			"-i",
			"--index-url",
			"--extra-index-url",
			"-t",
			"--target",
			"--registry",
			"-p",
			"--package",
			"--manifest-path",
			"--project",
			"--python",
			"--group",
			"-G",
			"--optional",
			"-F",
			"--features",
			"--vers",
			"--version",
			"-v",
		],
	);
	let first = plain.first().map_or("", |word| word.text.as_str());
	let second = plain.get(1).map_or("", |word| word.text.as_str());
	// A name that is not known can be any, and what comes from the project itself is not new.
	let named = |from: usize| {
		plain.iter().skip(from).any(|word| {
			!word.whole || !matches!(word.text.as_str(), "." | "./") && !word.text.starts_with(".[")
		})
	};
	match name {
		"npm" => matches!(first, "install" | "i" | "in" | "ins" | "add") && named(1),
		"pnpm" => matches!(first, "add" | "install" | "i") && named(1),
		"yarn" => {
			first == "add" && named(1)
				|| first == "global" && second == "add" && named(2)
				|| first == "workspace" && plain.get(2).is_some_and(|word| word.is("add"))
		}
		"bun" => matches!(first, "add" | "a" | "install" | "i") && named(1),
		"deno" => matches!(first, "add" | "install") && named(1),
		"expo" | "ng" => matches!(first, "install" | "add") && named(1),
		"pip" | "pip3" | "pipenv" | "conda" | "mamba" | "micromamba" | "easy_install" => {
			first == "install" && named(1) || name == "easy_install" && named(0)
		}
		"uv" => first == "add" && named(1) || first == "pip" && second == "install" && named(2),
		"poetry" | "pdm" | "rye" | "hatch" => first == "add" && named(1),
		"cargo" => first == "add" && named(1),
		"go" => first == "get" && named(1),
		"gem" => first == "install" && named(1),
		"bundle" | "bundler" => first == "add" && named(1),
		"composer" => first == "require" && named(1),
		"dotnet" => {
			first == "add" && plain.iter().any(|word| word.is("package"))
				|| first == "package" && second == "add"
		}
		"dart" | "flutter" => first == "pub" && second == "add" && named(2),
		"swift" => first == "package" && second == "add-dependency",
		"mix" => first == "igniter.install" && named(1),
		_ => false,
	}
}

/// True when the file is one where a project says which libraries it uses.
pub(crate) fn is_list(path: &str) -> bool {
	kind(path).is_some()
}

/// True when one of these files of a copy, by their path from its root, has a library that it did not
/// have `before`.
pub(crate) fn in_copy(
	root: &Path,
	lists: impl IntoIterator<Item = impl AsRef<str>>,
	before: impl Fn(&str) -> Option<String>,
) -> bool {
	lists.into_iter().any(|path| {
		let path = path.as_ref();
		match untrusted::read(root, path, LARGEST) {
			Ok(now) => is_new(
				path,
				before(path).as_deref(),
				&String::from_utf8_lossy(&now),
			),
			// One that is a link, or that can't be read, could have any.
			Err(error) => error.kind() != ErrorKind::NotFound,
		}
	})
}

/// True when `now` has a library that `before` did not.
pub(crate) fn is_new(path: &str, before: Option<&str>, now: &str) -> bool {
	let Some(kind) = kind(path) else {
		return false;
	};
	let before = before.map_or_else(BTreeSet::new, |text| names(kind, text));
	!names(kind, now).is_subset(&before)
}

#[derive(Clone, Copy)]
enum Kind {
	/// The objects whose keys are names.
	Json(&'static [&'static str]),
	Toml,
	/// A name in each line.
	Lines,
	Go,
	/// What comes in quotes, or between brackets, after one of these.
	After(&'static [&'static str]),
	/// The keys below `dependencies:`.
	Yaml,
}

fn kind(path: &str) -> Option<Kind> {
	let name = path.rsplit('/').next().unwrap_or_default().to_lowercase();
	let end = name.rsplit_once('.').map_or("", |(_, end)| end);
	Some(match name.as_str() {
		"package.json" => Kind::Json(&[
			"dependencies",
			"devDependencies",
			"peerDependencies",
			"optionalDependencies",
		]),
		"composer.json" => Kind::Json(&["require", "require-dev"]),
		"deno.json" | "deno.jsonc" => Kind::Json(&["imports"]),
		"cargo.toml" | "pyproject.toml" | "pipfile" => Kind::Toml,
		"go.mod" => Kind::Go,
		"gemfile" => Kind::After(&["gem "]),
		"podfile" => Kind::After(&["pod "]),
		"pubspec.yaml" => Kind::Yaml,
		"pom.xml" => Kind::After(&["<artifactId>"]),
		"package.swift" => Kind::After(&[".package("]),
		"mix.exs" => Kind::After(&["{:"]),
		_ if name.starts_with("requirements") && matches!(end, "txt" | "in") => Kind::Lines,
		_ if name.ends_with(".gradle") || name.ends_with(".gradle.kts") => Kind::After(&[
			"implementation",
			"api",
			"compileOnly",
			"runtimeOnly",
			"testImplementation",
			"kapt",
			"ksp",
			"classpath",
		]),
		_ if matches!(end, "csproj" | "fsproj" | "vbproj") => {
			Kind::After(&["PackageReference Include="])
		}
		_ if end == "gemspec" => Kind::After(&["dependency "]),
		_ => return None,
	})
}

fn names(kind: Kind, text: &str) -> BTreeSet<String> {
	match kind {
		Kind::Json(keys) => serde_json::from_str::<Value>(text)
			.map(|json| {
				let lists = keys.iter().filter_map(|key| json.get(key)?.as_object());
				lists.flat_map(|list| list.keys().cloned()).collect()
			})
			.unwrap_or_default(),
		Kind::Toml => toml::from_str(text)
			.map(|table| {
				let mut found = BTreeSet::new();
				of_table(&table, &mut found);
				found
			})
			.unwrap_or_default(),
		Kind::Lines => text.lines().filter_map(requirement).collect(),
		Kind::Go => {
			let mut inside = false;
			let mut found = BTreeSet::new();
			for line in text.lines().map(str::trim) {
				let wanted = if let Some(rest) = line.strip_prefix("require") {
					inside = rest.trim() == "(";
					rest.trim().trim_start_matches('(')
				} else if inside && line != ")" {
					line
				} else {
					inside = false;
					continue;
				};
				// The ones that the libraries need themselves.
				if !wanted.contains("// indirect") && !wanted.starts_with("//") {
					found.extend(wanted.split_whitespace().next().map(str::to_owned));
				}
			}
			found
		}
		Kind::After(marks) => text
			.lines()
			.map(str::trim)
			.filter(|line| !line.starts_with("//") && !line.starts_with('#'))
			.filter_map(|line| {
				let rest = marks.iter().find_map(|mark| line.split_once(mark))?.1;
				let name = rest
					.split(|c: char| "\"'<>(),".contains(c) || c.is_whitespace())
					.find(|part| !part.is_empty() && *part != "url:" && *part != "name:")?;
				// The version of one that was already there is not another library.
				let name = match name.split(':').collect::<Vec<_>>()[..] {
					[group, name, _] => format!("{group}:{name}"),
					_ => name.to_owned(),
				};
				Some(name)
			})
			.collect(),
		Kind::Yaml => {
			let mut inside = false;
			let mut found = BTreeSet::new();
			for line in text.lines() {
				let depth = line.len() - line.trim_start().len();
				let Some((key, _)) = line.trim().split_once(':') else {
					continue;
				};
				match depth {
					0 => inside = key.ends_with("dependencies"),
					2 if inside && !key.starts_with('#') => _ = found.insert(key.to_owned()),
					_ => {}
				}
			}
			found
		}
	}
}

/// The libraries of a `Cargo.toml`, a `pyproject.toml` or a `Pipfile`, wherever their tables are.
fn of_table(table: &toml::Table, found: &mut BTreeSet<String>) {
	for (key, value) in table {
		let is_list = key.ends_with("dependencies")
			|| matches!(
				key.as_str(),
				"packages" | "dev-packages" | "dependency-groups"
			);
		match value {
			toml::Value::Array(all) if is_list => {
				found.extend(all.iter().filter_map(|one| requirement(one.as_str()?)));
			}
			toml::Value::Table(all) if is_list => {
				for (name, value) in all {
					match value {
						// A group of them, by the name of the group.
						toml::Value::Array(all) if key != "dependencies" => {
							found.extend(all.iter().filter_map(|one| requirement(one.as_str()?)));
						}
						_ => _ = found.insert(name.clone()),
					}
				}
			}
			toml::Value::Table(inside) => of_table(inside, found),
			_ => {}
		}
	}
}

/// `requests[socks]>=2.0 ; python_version > "3.8"` is requests.
fn requirement(line: &str) -> Option<String> {
	let line = line.trim();
	if line.is_empty() || line.starts_with(['#', '-', '.']) {
		return None;
	}
	let name = line.split(|c: char| !(c.is_alphanumeric() || "-_./@:".contains(c)));
	let name = name.into_iter().next().unwrap_or_default();
	(!name.is_empty()).then(|| name.to_lowercase().replace('_', "-"))
}
