//! Knows which commands put the web of a project to work.

use std::{fs, path::Path};

use crate::limits::{
	Place,
	programs::{behind, only_look, positionals},
	shell::{self, Call},
};

/// How a line has to do with the web of the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Starts {
	Nothing,
	/// It starts it, and does nothing else but look.
	Web,
	/// It starts it, and does other things too.
	More,
}

/// A script of the project can call another.
const DEEPEST: usize = 3;
const LARGEST: u64 = 1024 * 1024;

pub(crate) fn starts(line: &str, place: &Place) -> Starts {
	starts_within(line, &place.folder, &place.home, DEEPEST)
}

fn starts_within(line: &str, folder: &Path, home: &Path, left: usize) -> Starts {
	let read = shell::read(line, folder, home);
	let (mut web, mut more) = (false, !read.clear || read.sets);
	for call in &read.calls {
		if is_web(call, home, left) {
			web = true;
		} else if !is_quiet(call) {
			more = true;
		}
	}
	match (web, more) {
		(false, _) => Starts::Nothing,
		(true, false) => Starts::Web,
		(true, true) => Starts::More,
	}
}

/// Waiting, or what only looks: it goes with a server and changes nothing.
fn is_quiet(call: &Call) -> bool {
	let alone = shell::Line {
		calls: vec![call.clone()],
		clear: true,
		sets: false,
	};
	matches!(call.program(), "sleep" | "wait" | "cd" | "true")
		|| only_look(&alone)
		|| matches!(call.program(), "sh" | "bash" | "zsh")
			&& call
				.args()
				.first()
				.is_some_and(|arg| arg.is("-c") || arg.is("-lc"))
}

fn is_web(call: &Call, home: &Path, left: usize) -> bool {
	let words = behind(&call.words);
	let Some((program, args)) = words.split_first() else {
		return false;
	};
	if args
		.iter()
		.any(|arg| matches!(arg.text.as_str(), "--help" | "-h" | "--version"))
	{
		return false;
	}
	let name = program.text.rsplit('/').next().unwrap_or_default();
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
			"-p",
			"--port",
			"-H",
			"--host",
			"-c",
			"--config",
			"--root",
			"-f",
		],
	);
	let first = plain.first().map_or("", |word| word.text.as_str());
	let second = plain.get(1).map_or("", |word| word.text.as_str());
	let has = |option: &str| args.iter().any(|arg| arg.text == option);
	match name {
		"npm" | "pnpm" | "yarn" | "bun" => {
			let script = match first {
				"run" | "run-script" => second,
				// The ones that these programs have for themselves are not scripts.
				"start" | "dev" | "serve" | "preview" => first,
				_ if name == "npm" => return false,
				_ => first,
			};
			is_script(call, script, home, left)
		}
		"deno" if first == "task" => is_script(call, second, home, left),
		"make" | "gmake" | "just" | "task" | "turbo" | "nx" | "moon" | "mise" | "composer"
		| "poe" | "invoke" | "foreman" | "overmind" | "hivemind" => {
			plain.iter().any(|word| is_named(&word.text)) || name == "overmind" && first == "s"
		}
		"vite" | "astro" => matches!(first, "" | "dev" | "serve" | "preview"),
		"next" | "nuxt" | "nuxi" | "remix" | "expo" | "gatsby" | "react-scripts" | "wrangler"
		| "vercel" | "netlify" | "svelte-kit" | "rsbuild" | "docusaurus" | "eleventy" | "vinxi"
		| "storybook" | "react-router" => {
			matches!(first, "dev" | "develop" | "start" | "serve" | "preview")
		}
		"ng" | "vue-cli-service" | "webpack" | "ionic" | "hugo" | "jekyll" | "mkdocs" | "trunk"
		| "zola" => matches!(first, "serve" | "server" | "s") || name == "hugo" && has("-D"),
		"parcel" => matches!(first, "" | "serve") || first.ends_with(".html"),
		"webpack-dev-server" | "serve" | "http-server" | "live-server" | "browser-sync"
		| "uvicorn" | "gunicorn" | "hypercorn" | "daphne" | "puma" | "rackup" | "http.server"
		| "json-server" | "caddy" | "air" | "nodemon" => true,
		"rails" => matches!(first, "s" | "server"),
		"artisan" => first == "serve",
		"manage.py" | "django-admin" => matches!(first, "runserver" | "runserver_plus"),
		"flask" | "fastapi" => matches!(first, "run" | "dev"),
		"streamlit" | "shopify" => first == "run" || second == "dev",
		"mix" => first == "phx.server",
		"symfony" => first.contains("serve"),
		"dotnet" => matches!(first, "run" | "watch"),
		"php" => has("-S") || second == "serve" && first == "artisan",
		"python" | "python3" | "py" => second == "runserver",
		"gradle" | "gradlew" => plain.iter().any(|word| word.text.ends_with("bootRun")),
		"mvn" | "mvnw" => plain
			.iter()
			.any(|word| word.text.ends_with("spring-boot:run")),
		_ => false,
	}
}

/// A script of the project, by what it runs. If nobody can read it, its name says it.
fn is_script(call: &Call, script: &str, home: &Path, left: usize) -> bool {
	let folder = call.folder.as_deref();
	let Some(line) = folder.and_then(|folder| written(folder, script)) else {
		return is_named(script);
	};
	let Some((folder, left)) = folder.zip(left.checked_sub(1)) else {
		return is_named(script);
	};
	starts_within(&line, folder, home, left) != Starts::Nothing || is_named(script)
}

/// `docs:dev` and not `build:dev`.
fn is_named(script: &str) -> bool {
	let mut parts = script.split([':', '-', '.', '_']);
	let other = |part: &str| {
		matches!(
			part,
			"build" | "test" | "tests" | "lint" | "check" | "clean" | "format" | "stop" | "deploy"
		)
	};
	!parts.clone().any(other)
		&& parts.any(|part| {
			matches!(
				part,
				"dev" | "develop" | "start" | "serve" | "server" | "preview" | "runserver"
			)
		})
}

/// The line of a script, from the nearest `package.json` or `deno.json`.
fn written(folder: &Path, script: &str) -> Option<String> {
	folder.ancestors().take(6).find_map(|folder| {
		["package.json", "deno.json"].iter().find_map(|file| {
			let path = folder.join(file);
			fs::metadata(&path)
				.ok()
				.filter(|file| file.is_file() && file.len() <= LARGEST)?;
			let json: serde_json::Value =
				serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
			let scripts = json.get("scripts").or_else(|| json.get("tasks"))?;
			Some(scripts.get(script)?.as_str()?.to_owned())
		})
	})
}
