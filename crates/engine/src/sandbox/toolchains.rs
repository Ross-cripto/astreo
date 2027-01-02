//! The languages and tools that the person has, found from their `PATH`.
//!
//! What is opened is the installation of each one, never the folder of the person it lives in: next to
//! them there are tokens (`~/.cargo/credentials.toml`) and the data of everything else (`~/.local/share`).

use std::{
	collections::BTreeSet,
	ffi::{OsStr, OsString},
	path::{Path, PathBuf},
};

use super::Who;

#[derive(Debug, Default)]
pub(super) struct Toolchains {
	/// Files and folders to read, by their real path, none inside another.
	pub readable: Vec<PathBuf>,
	/// The folders of the `PATH` inside.
	pub path: Vec<PathBuf>,
	pub environment: Vec<(String, OsString)>,
}

/// A folder of the `PATH` counts when it has one of these. The names matter: the folders of other
/// programs (`~/.fly/bin`, `~/.orbstack/bin`) have keys beside them.
const TOOLS: &[&str] = &[
	"node", "npm", "npx", "corepack", "pnpm", "yarn", "bun", "deno", "python", "python3", "pip3",
	"uv", "poetry", "pdm", "ruby", "bundle", "gem", "go", "cargo", "rustc", "java", "javac", "mvn",
	"gradle", "kotlin", "scala", "sbt", "dotnet", "php", "composer", "perl", "elixir", "erl",
	"ghc", "cabal", "stack", "swift", "zig", "dart", "flutter", "lua", "luajit", "julia", "R",
	"ocaml", "opam", "clang", "gcc", "cmake", "make", "ninja", "meson", "bazel", "just", "git",
	"rg", "fd", "jq",
];

const AGENTS: &[&str] = &["claude", "codex"];

/// What an agent of a project of others has: with no shell, the rest would be there only for who finds a
/// way to have one.
const OF_A_READER: &[&str] = &["node", "git", "rg"];

fn tools(who: Who) -> Vec<&'static str> {
	match who {
		Who::Task => [TOOLS, AGENTS].concat(),
		Who::Reader => [OF_A_READER, AGENTS].concat(),
		Who::Stranger(_) => TOOLS.to_vec(),
	}
}

/// What an installation has. `var`, the rest of `etc` and what isn't here stay out: in the folder of
/// Homebrew they are the person's databases and the keys of their services.
const PARTS: &[&str] = &[
	"bin",
	"sbin",
	"lib",
	"lib64",
	"libexec",
	"include",
	"share",
	"opt",
	"Cellar",
	"Frameworks",
	"ssl",
	"conf",
	"jmods",
	"release",
	"Python",
	"Resources",
	"etc/openssl",
	"etc/openssl@1.1",
	"etc/openssl@3",
	"etc/ca-certificates",
	"etc/gitconfig",
];

const PARTS_OF_GO: &[&str] = &["src", "pkg", "go.env", "VERSION"];

/// The tools that choose a version when they are called, and the variable that says where they live.
const SHIMS: &[(&str, &str)] = &[
	("pyenv", "PYENV_ROOT"),
	("rbenv", "RBENV_ROOT"),
	("nodenv", "NODENV_ROOT"),
	("goenv", "GOENV_ROOT"),
	("jenv", "JENV_ROOT"),
	("asdf", "ASDF_DATA_DIR"),
	("mise", "MISE_DATA_DIR"),
	("volta", "VOLTA_HOME"),
];

/// `variable` gives the person's own, for the tools that were moved from where they usually are.
pub(super) fn find(
	path: &OsStr,
	home: &Path,
	variable: impl Fn(&str) -> Option<OsString>,
	who: Who,
) -> Toolchains {
	let wanted = tools(who);
	let mut found = Toolchains::default();
	let mut readable = BTreeSet::new();
	for folder in std::env::split_paths(path).filter(|folder| folder.is_absolute()) {
		let Ok(folder) = folder.canonicalize() else {
			continue;
		};
		if is_system(&folder) || found.path.contains(&folder) {
			continue;
		}
		let tools: Vec<_> = wanted
			.iter()
			.map(|tool| folder.join(tool))
			.filter(|tool| tool.is_file())
			.collect();
		if tools.is_empty() {
			continue;
		}
		for tool in &tools {
			let Ok(real) = tool.canonicalize() else {
				continue;
			};
			for place in [tool, &real] {
				readable.extend(installation(place, home));
				if let Some((name, root)) = shims(place)
					&& !found.environment.iter().any(|(own, _)| own == name)
				{
					found.environment.push((name.to_owned(), root.into()));
				}
			}
		}
		if folder.join("rustup").is_file()
			&& !found
				.environment
				.iter()
				.any(|(name, _)| name == "RUSTUP_HOME")
		{
			let rustup =
				variable("RUSTUP_HOME").map_or_else(|| home.join(".rustup"), PathBuf::from);
			if let Ok(rustup) = rustup.canonicalize() {
				readable.extend(
					["toolchains", "settings.toml", "update-hashes"]
						.map(|part| rustup.join(part))
						.into_iter()
						.filter(|part| part.exists()),
				);
				found
					.environment
					.push(("RUSTUP_HOME".into(), rustup.into()));
			}
		}
		found.path.push(folder);
	}
	found.readable = outermost(readable);
	found
}

fn is_system(folder: &Path) -> bool {
	["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
		.iter()
		.any(|system| folder == Path::new(system))
}

/// What has to be read for that program to work.
pub(super) fn installation(program: &Path, home: &Path) -> Vec<PathBuf> {
	// Its store is made to be read by everybody, and its programs are spread all over it.
	if program.starts_with("/nix/store") {
		return vec!["/nix/store".into()];
	}
	let mut parts = vec![program.to_owned()];
	if let Some((_, root)) = shims(program) {
		parts.push(root);
		return parts;
	}
	let folder = program.parent();
	let root = folder
		.filter(|folder| {
			folder
				.file_name()
				.is_some_and(|name| name == "bin" || name == "sbin")
		})
		.and_then(Path::parent);
	// What Homebrew installs looks for its libraries through the folder that has them all.
	let homebrew = program
		.ancestors()
		.find(|folder| folder.ends_with("Cellar"))
		.and_then(Path::parent);
	for root in [root, homebrew]
		.into_iter()
		.flatten()
		.filter(|root| is_an_installation(root, home))
	{
		let go = root.join("src/runtime").is_dir();
		let more = if go { PARTS_OF_GO } else { &[] };
		parts.extend(
			PARTS
				.iter()
				.chain(more)
				.map(|part| root.join(part))
				.filter(|part| part.exists()),
		);
	}
	parts
}

/// In the home, only the folders that programs make for themselves: `~/.nvm/versions/node/v24.0.0`, but
/// not `~/bin` nor `~/.local`, where each thing is of someone different.
fn is_an_installation(root: &Path, home: &Path) -> bool {
	if home.starts_with(root) {
		return false;
	}
	let Ok(inside) = root.strip_prefix(home) else {
		return true;
	};
	let hidden = inside
		.iter()
		.next()
		.is_some_and(|first| first == "Library" || first.as_encoded_bytes().starts_with(b"."));
	let shared = [".local", "Library"]
		.iter()
		.any(|shared| inside == Path::new(shared));
	root.join("conda-meta").is_dir() || (hidden && !shared)
}

/// The tool whose shim is that program, as the variable that says where it lives and the place itself.
fn shims(program: &Path) -> Option<(&'static str, PathBuf)> {
	let folder = program.parent()?;
	let root = folder.parent()?;
	let name = root.file_name()?.to_str()?;
	let (tool, variable) = SHIMS
		.iter()
		.find(|(tool, _)| name.strip_prefix('.').unwrap_or(name) == *tool)?;
	let expected = if *tool == "volta" { "bin" } else { "shims" };
	(folder.file_name()? == expected).then(|| (*variable, root.to_owned()))
}

/// The same places without those that are inside another.
pub(super) fn outermost(places: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
	// In this order a folder comes before what it has inside.
	let sorted: BTreeSet<_> = places.into_iter().collect();
	let mut kept: Vec<PathBuf> = Vec::new();
	for place in sorted {
		if !kept.last().is_some_and(|last| place.starts_with(last)) {
			kept.push(place);
		}
	}
	kept
}

#[cfg(test)]
mod tests {
	use std::{fs, os::unix::fs::symlink};

	use super::*;

	/// A home with those files, empty.
	fn home_with(files: &[&str]) -> tempfile::TempDir {
		let home = tempfile::tempdir().unwrap();
		for file in files {
			let file = home.path().join(file);
			fs::create_dir_all(file.parent().unwrap()).unwrap();
			fs::write(file, "").unwrap();
		}
		home
	}

	/// What is opened with those folders of the home in the `PATH`, as it is written from the home.
	fn opened(home: &Path, path: &[&str]) -> (Vec<String>, Toolchains) {
		let home = home.canonicalize().unwrap();
		let path = std::env::join_paths(path.iter().map(|folder| home.join(folder))).unwrap();
		let found = find(&path, &home, |_| None, Who::Task);
		let shown = |place: &PathBuf| {
			place
				.strip_prefix(&home)
				.unwrap()
				.to_str()
				.unwrap()
				.to_owned()
		};
		(found.readable.iter().map(shown).collect(), found)
	}

	#[test]
	fn a_version_of_node_opens_without_its_neighbours() {
		let home = home_with(&[
			".nvm/versions/node/v24/bin/node",
			".nvm/versions/node/v24/lib/node_modules/npm/index.js",
			".nvm/versions/node/v24/etc/npmrc",
			".nvm/versions/node/v20/bin/node",
			".nvm/alias/default",
		]);
		let (places, found) = opened(
			home.path(),
			&[".nvm/versions/node/v24/bin", ".nvm/alias", "missing"],
		);
		assert_eq!(
			places,
			[".nvm/versions/node/v24/bin", ".nvm/versions/node/v24/lib"]
		);
		assert_eq!(found.path.len(), 1);
	}

	#[test]
	fn rust_opens_without_the_tokens_of_cargo() {
		let home = home_with(&[
			".cargo/bin/cargo",
			".cargo/bin/rustup",
			".cargo/credentials.toml",
			".cargo/config.toml",
			".rustup/toolchains/stable/bin/rustc",
			".rustup/settings.toml",
		]);
		let (places, found) = opened(home.path(), &[".cargo/bin"]);
		assert_eq!(
			places,
			[".cargo/bin", ".rustup/settings.toml", ".rustup/toolchains"]
		);
		assert_eq!(found.environment[0].0, "RUSTUP_HOME");
	}

	#[test]
	fn in_a_shared_folder_only_the_program_opens() {
		let home = home_with(&[
			".local/bin/uv",
			".local/share/keyrings/login",
			".local/share/claude/versions/2.0",
			"bin/node",
			"Code/other/bin/python3",
			"Code/other/lib/secret",
			".fly/bin/flyctl",
			".fly/config.yml",
		]);
		symlink(
			home.path().join(".local/share/claude/versions/2.0"),
			home.path().join(".local/bin/claude"),
		)
		.unwrap();
		let (places, _) = opened(
			home.path(),
			&[".local/bin", "bin", "Code/other/bin", ".fly/bin"],
		);
		assert_eq!(
			places,
			[
				".local/bin/claude",
				".local/bin/uv",
				".local/share/claude/versions/2.0",
				"Code/other/bin/python3",
				"bin/node"
			]
		);
	}

	#[test]
	fn shims_open_with_all_their_versions() {
		let home = home_with(&[
			".pyenv/shims/python3",
			".pyenv/versions/3.13/bin/python3",
			".volta/bin/node",
		]);
		let (places, found) = opened(home.path(), &[".pyenv/shims", ".volta/bin"]);
		assert_eq!(places, [".pyenv", ".volta"]);
		let names: Vec<_> = found
			.environment
			.iter()
			.map(|(name, _)| name.as_str())
			.collect();
		assert_eq!(names, ["PYENV_ROOT", "VOLTA_HOME"]);
	}

	#[test]
	fn homebrew_opens_without_its_data() {
		let home = home_with(&[
			"brew/Cellar/node/24/bin/node",
			"brew/Cellar/icu/1/lib/icu.dylib",
			"brew/var/postgres/data",
			"brew/etc/redis.conf",
			"brew/etc/openssl@3/cert.pem",
			"brew/lib/x",
		]);
		let brew = home.path().canonicalize().unwrap().join("brew");
		let places = outermost(installation(
			&brew.join("Cellar/node/24/bin/node"),
			Path::new("/Users/someone"),
		));
		let shown: Vec<_> = places
			.iter()
			.map(|place| place.strip_prefix(&brew).unwrap().to_str().unwrap())
			.collect();
		assert_eq!(shown, ["Cellar", "etc/openssl@3", "lib"]);
	}
}
