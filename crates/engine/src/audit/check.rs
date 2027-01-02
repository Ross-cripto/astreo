//! Knows which of the commands of a line check something, and what came out of them.

use std::{
	path::{Path, PathBuf},
	time::SystemTime,
};

use serde::{Deserialize, Serialize};

use super::output;
use crate::limits::{
	Place,
	programs::{behind, positionals},
	shell::{self, Call, Word},
};

/// How much of the end of an output is kept.
pub(crate) const TAIL: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
	Tests,
	Types,
	/// The style of the code and the mistakes that can be seen without running it.
	Lint,
	Build,
}

impl CheckKind {
	pub const ALL: [Self; 4] = [Self::Tests, Self::Types, Self::Lint, Self::Build];
}

/// How many tests passed and failed in a line that runs them. Nothing when it runs none, or they were
/// not counted, or it ended badly and no test says why.
pub(crate) fn test_counts(
	line: &str,
	folder: &Path,
	exit: i32,
	output: &str,
) -> Option<(usize, usize)> {
	let place = Place {
		project: crate::ProjectId(0),
		copy: folder.into(),
		folder: folder.into(),
		home: folder.into(),
		writable: Vec::new(),
		branch: None,
		protected: Vec::new(),
	};
	let now = SystemTime::now();
	let run = Run::new(line, &place, (now, now), Some(exit), output)?;
	let check = run.check(CheckKind::Tests)?;
	let Some(Count::Tests { passed, failed, .. }) = check.count else {
		return None;
	};
	let told = passed + failed > 0 && (check.good || failed > 0);
	told.then_some((passed as usize, failed as usize))
}

/// A command line that checked something, with what it said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
	pub line: String,
	pub folder: PathBuf,
	pub started: SystemTime,
	pub ended: SystemTime,
	/// Nothing if it was cut before its end.
	pub exit: Option<i32>,
	/// Its last lines, without colours.
	pub output: String,
	/// At most one of each kind.
	pub checks: Vec<Check>,
}

/// What a line says about one thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
	pub kind: CheckKind,
	pub good: bool,
	/// False when it was asked only for a part, such as one file of tests.
	pub whole: bool,
	/// Nothing when the output has no numbers that we know how to read.
	pub count: Option<Count>,
	/// The programs, as far as they are known by their name or by what they write.
	pub tools: Vec<String>,
	/// The commands of the line that do it, without what goes around them.
	pub commands: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Count {
	Tests {
		passed: u32,
		failed: u32,
		skipped: u32,
	},
	Problems {
		errors: u32,
		warnings: u32,
	},
}

impl Run {
	/// Nothing when the line checks nothing, or does not let it be known how it went: then it is not a
	/// fact for the audit. `output` is all that it wrote.
	pub fn new(
		line: &str,
		place: &Place,
		(started, ended): (SystemTime, SystemTime),
		exit: Option<i32>,
		output: &str,
	) -> Option<Self> {
		let output = output::without_colors(output);
		let checks = checks(line, place, exit, &output);
		if checks.is_empty() {
			return None;
		}
		Some(Self {
			line: line.trim().into(),
			folder: place.folder.clone(),
			started,
			ended,
			exit,
			output: end_of(&output).into(),
			checks,
		})
	}

	/// The program of a guardrail, by the name of its file.
	pub(crate) fn of_guardrail(
		file: &str,
		folder: &Path,
		(started, ended): (SystemTime, SystemTime),
		exit: Option<i32>,
		output: &str,
	) -> Self {
		let output = output::without_colors(output);
		Self {
			line: file.into(),
			folder: folder.into(),
			started,
			ended,
			exit,
			output: end_of(&output).trim_end().into(),
			checks: Vec::new(),
		}
	}

	pub(super) fn when(&self) -> (SystemTime, SystemTime) {
		(self.started, self.ended)
	}

	pub fn check(&self, kind: CheckKind) -> Option<&Check> {
		self.checks.iter().find(|check| check.kind == kind)
	}
}

fn end_of(output: &str) -> &str {
	let mut start = output.len().saturating_sub(TAIL);
	while !output.is_char_boundary(start) {
		start += 1;
	}
	&output[start..]
}

/// The commands of a line as they are compared with the ones that an agent says it ran.
pub(super) fn commands(line: &str) -> Vec<String> {
	// Where it runs changes nothing of its words.
	let folder = Path::new("/");
	shell::read(line, folder, folder)
		.calls
		.iter()
		.map(written)
		.collect()
}

fn written(call: &Call) -> String {
	let words: Vec<&str> = call.words.iter().map(|word| word.text.as_str()).collect();
	words.join(" ")
}

/// What a command is for.
struct Aim {
	/// Nothing when only its output can tell, such as `make ci`.
	kind: Option<CheckKind>,
	whole: bool,
	tool: Option<String>,
}

fn checks(line: &str, place: &Place, exit: Option<i32>, output: &str) -> Vec<Check> {
	let read = shell::read(line, &place.folder, &place.home);
	let aims: Vec<(usize, Aim)> = read
		.calls
		.iter()
		.enumerate()
		.flat_map(|(at, call)| aims(&call.words).into_iter().map(move |aim| (at, aim)))
		.collect();
	CheckKind::ALL
		.into_iter()
		.filter_map(|kind| {
			let known = aims.iter().any(|(_, aim)| aim.kind == Some(kind));
			let mine: Vec<&(usize, Aim)> = aims
				.iter()
				.filter(|(_, aim)| match aim.kind {
					Some(own) => own == kind,
					None => !known && kind == CheckKind::Tests,
				})
				.collect();
			let last = mine.iter().map(|(at, _)| *at).max()?;
			let sure = read.clear && mine.iter().all(|(at, _)| read.calls[*at].sure);
			let ended_well = exit == Some(0);
			let calls = || mine.iter().map(|(at, _)| &read.calls[*at]);
			let files: Vec<&Word> = calls().flat_map(|call| &call.writes).collect();
			// What is written is of the check, and not of something else that looks like it.
			let own = read.clear
				&& !line.contains("<<")
				&& read.calls.iter().enumerate().all(|(at, call)| {
					mine.iter().any(|(own, _)| *own == at) || adds_nothing(call, kind, &files)
				});
			let mut seen = output::read(kind, output);
			let good = match &seen {
				Some(seen) if seen.is_nothing() => return None,
				Some(seen) if !seen.good => false,
				// It says that all went well. If the line ended badly, it was something after it.
				Some(_) if own && exit.is_some() => ended_well || last + 1 < read.calls.len(),
				Some(_) if ended_well && sure => {
					seen = None;
					true
				}
				Some(_) => return None,
				None if !known => return None,
				None if ended_well && sure => {
					let blank = output.trim().is_empty();
					let absent = blank
						&& calls().any(|call| call.args().iter().any(|arg| arg.is("--if-present")));
					// A type check that finds nothing writes nothing. Tests always say something, and a
					// script with that name can do anything.
					let ran = !blank
						&& files.is_empty()
						&& mine.iter().all(|(_, aim)| aim.tool.is_some());
					if absent || kind == CheckKind::Tests && !ran {
						return None;
					}
					true
				}
				None if !ended_well && read.calls.len() == 1 => false,
				None => return None,
			};
			let mut tools: Vec<String> = mine
				.iter()
				.filter_map(|(_, aim)| aim.tool.clone())
				.collect();
			tools.extend(
				seen.iter()
					.flat_map(|seen| &seen.tools)
					.map(|tool| (*tool).to_owned()),
			);
			tools.sort();
			tools.dedup();
			Some(Check {
				kind,
				good,
				whole: mine.iter().all(|(_, aim)| aim.whole),
				count: seen.and_then(|seen| seen.count),
				tools,
				commands: mine
					.iter()
					.map(|(at, _)| written(&read.calls[*at]))
					.collect(),
			})
		})
		.collect()
}

/// Whether what a command writes can't be taken for how a check went: it is nothing, something known, or
/// what the check wrote in one of these files.
fn adds_nothing(call: &Call, kind: CheckKind, files: &[&Word]) -> bool {
	let args = call.args();
	let first = args.first().map_or("", |arg| arg.text.as_str());
	match call.program() {
		":" | "[" | "[[" | "cd" | "cp" | "exit" | "export" | "false" | "kill" | "mkdir" | "mv"
		| "popd" | "pushd" | "rm" | "set" | "sleep" | "test" | "touch" | "true" | "unset"
		| "wait" => true,
		"git" => matches!(
			first,
			"add"
				| "checkout"
				| "commit"
				| "fetch"
				| "pull"
				| "push"
				| "stash"
				| "status"
				| "switch"
		),
		"npm" | "pnpm" | "yarn" | "bun" if matches!(first, "add" | "ci" | "i" | "install") => true,
		"echo" | "printf" => {
			let words: Vec<&str> = args
				.iter()
				.map(|arg| {
					if arg.whole {
						arg.text.as_str()
					} else if arg.written.is_empty() {
						"$"
					} else {
						arg.written.as_str()
					}
				})
				.collect();
			// How the one before ended.
			let text = words
				.join(" ")
				.replace("$?", "")
				.replace("${PIPESTATUS[0]}", "")
				.replace("\\n", "\n");
			!text.contains(['$', '`', '%', '\\']) && output::read(kind, &text).is_none()
		}
		"cat" | "tail" => positionals(args, &["-n", "-c"])
			.into_iter()
			.chain(&call.reads)
			.all(|file| files.iter().any(|own| own.whole && own.text == file.text)),
		"tee" => true,
		_ => !aims(&call.words).is_empty(),
	}
}

/// Options that make a program say something and check nothing.
const NOT_A_RUN: &[&str] = &[
	"--help",
	"-h",
	"--version",
	"--list",
	"--listTests",
	"--list-tests",
	"--collect-only",
	"--co",
	"--no-run",
	"--init",
	"--print-config",
	"--showConfig",
	"--watch",
	"--watchAll",
	"--ui",
	// What is expected is written again, so it always ends well.
	"-u",
	"--update",
	"--updateSnapshot",
	"--update-snapshots",
	"--snapshot-update",
];

/// Options that leave part of the tests out.
const A_PART: &[&str] = &[
	"-t",
	"-k",
	"-g",
	"-m",
	"-e",
	"-p",
	"-run",
	"--grep",
	"--filter",
	"--testNamePattern",
	"--testPathPattern",
	"--testPathPatterns",
	"--test",
	"--tests",
	"--lib",
	"--bin",
	"--bins",
	"--doc",
	"--package",
	"--project",
	"--example",
	"--lf",
	"--last-failed",
	"--changed",
	"--onlyChanged",
	"-o",
	"--shard",
	"--related",
	"--only",
	"--tag",
	"--group",
	"--testsuite",
	"--spec",
	"--exclude",
	"--skip",
	"--name",
];

fn aims(words: &[Word]) -> Vec<Aim> {
	let words = behind(words);
	let Some((program, args)) = words.split_first() else {
		return Vec::new();
	};
	if !program.whole
		|| args
			.iter()
			.any(|arg| NOT_A_RUN.contains(&arg.text.as_str()) || arg.text.starts_with("--watch="))
	{
		return Vec::new();
	}
	let name = shell::name(&program.text);
	let plain = positionals(
		args,
		&[
			"-C",
			"--prefix",
			"--filter",
			"-F",
			"-w",
			"--workspace",
			"--dir",
			"--cwd",
			"-f",
		],
	);
	let first = plain.first().map_or("", |word| word.text.as_str());
	let second = plain.get(1).map_or("", |word| word.text.as_str());
	let has = |options: &[&str]| args.iter().any(|arg| options.contains(&arg.text.as_str()));
	// How many of the plain words say what to do. The others say on what.
	let one = |kind: CheckKind, verbs: usize| {
		vec![Aim {
			kind: Some(kind),
			whole: is_whole(kind, args, plain.get(verbs..).unwrap_or_default()),
			tool: Some(name.to_owned()),
		}]
	};
	use CheckKind::{Build, Lint, Tests, Types};
	match (name, first) {
		(
			"jest" | "mocha" | "ava" | "tap" | "pytest" | "py.test" | "nose2" | "tox" | "nox"
			| "rspec" | "phpunit",
			_,
		)
		| ("pest" | "paratest" | "karma" | "ctest" | "cargo-nextest" | "unittest" | "testo", _) => {
			one(Tests, 0)
		}
		("vitest", "run") => one(Tests, 1),
		("vitest", "watch" | "list" | "init" | "bench") => Vec::new(),
		("vitest", _) => one(Tests, 0),
		("playwright", "test") | ("cypress", "run") => one(Tests, 1),
		("cargo", "test" | "t" | "nextest") => one(Tests, if first == "nextest" { 2 } else { 1 }),
		(
			"go" | "deno" | "swift" | "mix" | "flutter" | "dart" | "dotnet" | "ng" | "rails"
			| "artisan" | "manage.py" | "sbt" | "stack" | "cabal" | "zig" | "gleam",
			"test",
		) => one(Tests, 1),
		("bun", "test") => one(Tests, 1),
		("mvn" | "mvnw", "test" | "verify") | ("gradle" | "gradlew", "test" | "check") => {
			one(Tests, 1)
		}
		("node", _) if has(&["--test"]) => one(Tests, 0),
		("xcodebuild", _) if plain.iter().any(|word| word.is("test")) => one(Tests, plain.len()),

		("tsc" | "vue-tsc" | "svelte-check" | "mypy" | "pyright" | "basedpyright" | "ty", _) => {
			one(Types, 0)
		}
		("flow" | "deno" | "cargo" | "astro", "check") => one(Types, 1),

		(
			"eslint" | "oxlint" | "stylelint" | "flake8" | "pylint" | "rubocop" | "shellcheck"
			| "swiftlint",
			_,
		)
		| ("phpcs" | "actionlint" | "hadolint" | "markdownlint" | "ktlint" | "standard", _) => {
			one(Lint, 0)
		}
		("biome", "check" | "lint" | "ci") | ("ruff", "check") | ("golangci-lint", "run") => {
			one(Lint, 1)
		}
		("phpstan" | "psalm", _) => {
			one(Lint, usize::from(first == "analyse" || first == "analyze"))
		}
		("cargo", "clippy") | ("go", "vet") | ("deno" | "next", "lint") => one(Lint, 1),
		("dart" | "flutter", "analyze") | ("mix", "credo") => one(Lint, 1),
		("prettier", _) if has(&["--check", "-c", "-l", "--list-different"]) => one(Lint, 0),
		("ruff", "format") | ("cargo", "fmt") if has(&["--check"]) => one(Lint, 1),
		("black" | "isort", _) if has(&["--check", "--check-only"]) => one(Lint, 0),

		(
			"vite" | "next" | "nuxt" | "astro" | "ng" | "parcel" | "cargo" | "go" | "swift"
			| "dotnet",
			"build",
		)
		| ("flutter" | "gradle" | "gradlew" | "docker" | "remix" | "expo", "build") => one(Build, 1),
		("mvn" | "mvnw", "package" | "install" | "compile") => one(Build, 1),
		("webpack" | "rollup" | "tsup" | "tsdown", _) => one(Build, 0),

		("npm" | "pnpm" | "yarn" | "bun", _) => {
			let run = matches!(first, "run" | "run-script" | "rum");
			let script = if run { second } else { first };
			// `npm build` is not `npm run build`.
			let own =
				run || matches!(name, "pnpm" | "yarn") || matches!(first, "test" | "t" | "tst");
			if !own {
				return Vec::new();
			}
			let script = if matches!(script, "t" | "tst") {
				"test"
			} else {
				script
			};
			let more = plain.len() > 1 + usize::from(run)
				|| args.iter().any(|arg| A_PART.contains(&arg.text.as_str()));
			by_name(script).map_or_else(Vec::new, |kind| {
				vec![Aim {
					kind,
					whole: !more && !script.contains([':', '/']),
					tool: None,
				}]
			})
		}
		(
			"make" | "gmake" | "just" | "task" | "turbo" | "nx" | "moon" | "rake" | "composer"
			| "poe" | "invoke",
			_,
		)
		| ("lage" | "wireit" | "hatch" | "tusk" | "rush", _) => {
			let names = plain
				.iter()
				.filter(|word| !matches!(word.text.as_str(), "run" | "run-many"));
			let found: Vec<Aim> = names
				.filter_map(|word| by_name(&word.text))
				.map(|kind| Aim {
					kind,
					whole: true,
					tool: None,
				})
				.collect();
			if found.is_empty() && plain.is_empty() {
				vec![unknown()]
			} else {
				found
			}
		}
		// A script of the project: only what it writes can tell.
		(script, _) if program.text.contains('/') && !program.text.starts_with('/') => {
			by_script(script)
		}
		("sh" | "bash" | "zsh", script) if script.ends_with(".sh") => by_script(script),
		_ => Vec::new(),
	}
}

fn by_script(file: &str) -> Vec<Aim> {
	let name = file.rsplit('/').next().unwrap_or_default();
	by_name(name).map_or_else(Vec::new, |kind| {
		vec![Aim {
			kind,
			whole: true,
			tool: None,
		}]
	})
}

fn unknown() -> Aim {
	Aim {
		kind: None,
		whole: true,
		tool: None,
	}
}

/// What a script of a project does, by its name: `test:unit`, `type-check`. Nothing inside when it
/// could check something and the name does not say what.
fn by_name(name: &str) -> Option<Option<CheckKind>> {
	let words: Vec<&str> = name.split([':', '-', '_', '.', '/', '#']).collect();
	let has = |list: &[&str]| words.iter().any(|word| list.contains(word));
	if has(&["watch", "dev", "start", "serve", "update", "debug", "ui"]) {
		None
	} else if has(&["typecheck", "types", "tsc", "typings", "mypy", "pyright"])
		|| has(&["type", "ts"]) && has(&["check", "checks"])
	{
		Some(Some(CheckKind::Types))
	} else if has(&[
		"lint",
		"eslint",
		"clippy",
		"biome",
		"stylelint",
		"prettier",
		"style",
	]) || has(&["format", "fmt"]) && has(&["check"])
	{
		Some(Some(CheckKind::Lint))
	} else if has(&[
		"test",
		"tests",
		"spec",
		"specs",
		"e2e",
		"jest",
		"vitest",
		"playwright",
		"cypress",
		"pytest",
	]) {
		Some(Some(CheckKind::Tests))
	} else if has(&["build", "compile"]) {
		Some(Some(CheckKind::Build))
	} else if has(&[
		"check",
		"checks",
		"ci",
		"validate",
		"verify",
		"all",
		"precommit",
		"unit",
	]) {
		Some(None)
	} else {
		None
	}
}

fn is_whole(kind: CheckKind, args: &[Word], on: &[&Word]) -> bool {
	let everything = |text: &str| {
		matches!(
			text.trim_end_matches('/'),
			"." | "./..." | "..." | "test" | "tests" | "spec" | "src" | "clean"
		)
	};
	if kind == CheckKind::Tests {
		let parts = args.iter().any(|arg| {
			let name = arg.text.split('=').next().unwrap_or_default();
			A_PART.contains(&name)
		});
		!parts && on.iter().all(|word| everything(&word.text))
	} else {
		// `eslint src lib` is all of it, and `eslint src/app.ts` is not.
		on.iter().all(|word| {
			everything(&word.text)
				|| word.glob
				|| !word
					.text
					.rsplit('/')
					.next()
					.unwrap_or_default()
					.contains('.')
		})
	}
}
