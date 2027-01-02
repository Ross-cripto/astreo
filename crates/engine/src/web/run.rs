//! What starts the server of a project: what its files say, or what the person writes.

use std::{fmt, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::project::{Content, read_file};

/// How the server of a project starts.
///
/// It comes from files that an agent writes, so it only ever runs behind the wall, and each word goes
/// to the program as it is, with no shell to read it again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
	/// The program and what it is given. [`Run::PORT`] in them is changed for a port that is free.
	pub words: Vec<String>,
	/// Where it starts, from the folder of the project. Empty when it is that one.
	pub folder: String,
	/// Where it says that it listens. What counts is where it does.
	pub port: Option<u16>,
}

/// As it would be written in a terminal.
impl fmt::Display for Run {
	fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
		for (index, word) in self.words.iter().enumerate() {
			if index > 0 {
				out.write_str(" ")?;
			}
			if !word.is_empty()
				&& !word.contains(|c: char| c.is_whitespace() || "'\"\\".contains(c))
			{
				out.write_str(word)?;
			} else {
				write!(out, "'{}'", word.replace('\'', r"'\''"))?;
			}
		}
		Ok(())
	}
}

impl Run {
	pub const PORT: &str = "$PORT";

	/// Reads what the person wrote. None when there is nothing, or a quote is not closed.
	pub fn read(text: &str) -> Option<Self> {
		let mut words = Vec::new();
		let mut word: Option<String> = None;
		let mut letters = text.chars();
		while let Some(letter) = letters.next() {
			match letter {
				'\'' | '"' => {
					let word = word.get_or_insert_default();
					loop {
						match letters.next()? {
							end if end == letter => break,
							'\\' if letter == '"' => word.push(letters.next()?),
							other => word.push(other),
						}
					}
				}
				'\\' => word.get_or_insert_default().push(letters.next()?),
				space if space.is_whitespace() => words.extend(word.take()),
				other => word.get_or_insert_default().push(other),
			}
		}
		words.extend(word);
		(!words.is_empty()).then(|| Self::new(words))
	}

	fn new(mut words: Vec<String>) -> Self {
		// As in a terminal: `NAME=value program`.
		if words.first().is_some_and(|first| is_variable(first)) {
			words.insert(0, "env".into());
		}
		Self {
			words,
			..Self::default()
		}
	}
}

fn is_variable(word: &str) -> bool {
	word.split_once('=').is_some_and(|(name, _)| {
		!name.is_empty()
			&& !name.starts_with(|c: char| c.is_ascii_digit())
			&& name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
	})
}

const MOST: usize = 12;
/// The ones that start something to look at, and the best first.
const SCRIPTS: &[&str] = &["dev", "start", "develop", "serve", "preview", "storybook"];

/// What could start the server of the project in `folder`, and the best guess first.
pub(super) fn find(folder: &Path) -> Vec<Run> {
	let root = Folder {
		root: folder,
		path: String::new(),
	};
	let mut found = root.launch();
	found.extend(root.here());
	for inside in root.folders() {
		found.extend(inside.here());
		if ["apps", "packages"].contains(&&*inside.path) {
			found.extend(inside.folders().iter().flat_map(Folder::here));
		}
	}
	if found.is_empty() {
		found.extend(["", "public", "dist", "docs"].iter().find_map(|path| {
			let inside = root.inside(path);
			let run = Run::read("python3 -m http.server $PORT --bind 127.0.0.1")?;
			inside.has("index.html").then(|| inside.run(run))
		}));
	}
	let mut runs: Vec<Run> = Vec::new();
	for run in found {
		if !runs.contains(&run) {
			runs.push(run);
		}
	}
	runs.truncate(MOST);
	runs
}

/// What has to be done once before `run`, and where: the libraries of a copy don't come with it.
pub(super) fn before(folder: &Path, run: &Run) -> Option<Run> {
	let here = Folder {
		root: folder,
		path: run.folder.clone(),
	};
	let needs = |kind: &str| {
		let package = here.json("package.json");
		package[kind].as_object().is_some_and(|all| !all.is_empty())
	};
	if !needs("dependencies") && !needs("devDependencies") {
		return None;
	}
	let places = here.ancestors();
	if places.iter().any(|place| place.is_there("node_modules")) {
		return None;
	}
	let (manager, place) = here.manager();
	let lock = place.has("package-lock.json");
	// Without changing the versions that the project has written, which would be a change of the task.
	let line = match manager {
		"npm" if lock => "npm ci",
		"pnpm" => "pnpm install --frozen-lockfile",
		"bun" => "bun install --frozen-lockfile",
		"yarn" => "yarn install",
		_ => "npm install",
	};
	Run::read(line).map(|run| place.run(run))
}

/// A folder of the project.
struct Folder<'a> {
	root: &'a Path,
	path: String,
}

impl Folder<'_> {
	fn inside(&self, name: &str) -> Self {
		let path = match &*self.path {
			"" => name.to_owned(),
			path => format!("{path}/{name}"),
		};
		Self {
			root: self.root,
			path,
		}
	}

	/// From this one to that of the project.
	fn ancestors(&self) -> Vec<Self> {
		let mut all = Vec::new();
		let mut path = &*self.path;
		while !path.is_empty() {
			all.push(path.to_owned());
			path = path.rsplit_once('/').map_or("", |(before, _)| before);
		}
		all.push(String::new());
		let root = self.root;
		all.into_iter().map(|path| Self { root, path }).collect()
	}

	/// The folders of this one where a project can be.
	fn folders(&self) -> Vec<Self> {
		let Ok(entries) = self.root.join(&self.path).read_dir() else {
			return Vec::new();
		};
		let mut names: Vec<String> = entries
			.flatten()
			// A link could lead out of the project.
			.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
			.filter_map(|entry| entry.file_name().into_string().ok())
			.filter(|name| {
				let not = ["node_modules", "vendor", "target", "dist", "build"];
				!name.starts_with('.') && !not.contains(&&**name)
			})
			.take(200)
			.collect();
		names.sort();
		names.iter().map(|name| self.inside(name)).collect()
	}

	fn text(&self, name: &str) -> Option<String> {
		match read_file(self.root, None, &self.inside(name).path) {
			Ok(Content::Text { text, .. }) => Some(text.to_string()),
			_ => None,
		}
	}

	fn has(&self, name: &str) -> bool {
		let path = self.root.join(&self.path).join(name);
		path.symlink_metadata().is_ok_and(|about| about.is_file())
	}

	fn is_there(&self, name: &str) -> bool {
		self.root.join(&self.path).join(name).exists()
	}

	fn json(&self, name: &str) -> Value {
		self.text(name)
			.and_then(|text| serde_json::from_str(&text).ok())
			.unwrap_or_default()
	}

	fn run(&self, run: Run) -> Run {
		Run {
			folder: self.path.clone(),
			..run
		}
	}

	/// What the project itself says, in the file that agents write for this.
	fn launch(&self) -> Vec<Run> {
		let launch = self.json(".claude/launch.json");
		let read = |one: &Value| {
			let text = |name: &str| one[name].as_str().filter(|text| !text.is_empty());
			let program = text("runtimeExecutable").or_else(|| text("program").map(|_| "node"))?;
			let list = |name: &str| one[name].as_array().cloned().unwrap_or_default();
			let mut words: Vec<String> = one["env"]
				.as_object()
				.into_iter()
				.flatten()
				.filter_map(|(name, value)| Some(format!("{name}={}", value.as_str()?)))
				.filter(|word| is_variable(word))
				.collect();
			words.push(program.to_owned());
			let given = list("runtimeArgs");
			words.extend(given.iter().filter_map(Value::as_str).map(str::to_owned));
			words.extend(text("program").map(str::to_owned));
			let given = list("args");
			words.extend(given.iter().filter_map(Value::as_str).map(str::to_owned));
			let folder = text("cwd").unwrap_or_default();
			let folder = folder.trim_start_matches("${workspaceFolder}");
			let folder = folder.trim_start_matches("./").trim_matches('/');
			Some(Run {
				folder: if folder == "." { "" } else { folder }.to_owned(),
				port: one["port"].as_u64().and_then(|port| port.try_into().ok()),
				..Run::new(words)
			})
		};
		let all = launch["configurations"].as_array();
		all.into_iter()
			.flatten()
			.filter_map(read)
			.take(MOST)
			.collect()
	}

	/// The one that the project uses to install, and where it does.
	fn manager(&self) -> (&'static str, Self) {
		const LOCKS: &[(&str, &str)] = &[
			("pnpm-lock.yaml", "pnpm"),
			("yarn.lock", "yarn"),
			("bun.lock", "bun"),
			("bun.lockb", "bun"),
			("package-lock.json", "npm"),
		];
		for place in self.ancestors() {
			if let Some((_, manager)) = LOCKS.iter().find(|(lock, _)| place.has(lock)) {
				return (manager, place);
			}
			let package = place.json("package.json");
			let said = package["packageManager"].as_str().unwrap_or_default();
			let known = ["pnpm", "yarn", "bun", "npm"];
			if let Some(manager) = known.iter().find(|name| said.starts_with(**name)) {
				return (manager, place);
			}
		}
		let (root, path) = (self.root, self.path.clone());
		("npm", Self { root, path })
	}

	/// What starts something that is in this very folder.
	fn here(&self) -> Vec<Run> {
		let mut runs: Vec<String> = Vec::new();
		let package = self.json("package.json");
		let manager = self.manager().0;
		let deno = ["deno.json", "deno.jsonc"].map(|name| self.json(name));
		for name in SCRIPTS {
			if package["scripts"].get(name).is_some() {
				runs.push(format!("{manager} run {name}"));
			}
			if deno.iter().any(|deno| deno["tasks"].get(name).is_some()) {
				runs.push(format!("deno task {name}"));
			}
		}
		runs.extend(self.python());

		let cargo = self.text("Cargo.toml").unwrap_or_default();
		let of_web = ["axum", "actix-web", "rocket", "warp", "poem", "leptos"];
		let rails = self.has("bin/rails");
		let java = self.is_there("src/main");
		let known = [
			(rails, "bin/rails server"),
			(self.has("config.ru") && !rails, "bundle exec rackup"),
			(
				self.has("_config.yml") && self.has("Gemfile"),
				"bundle exec jekyll serve",
			),
			(self.has("artisan"), "php artisan serve"),
			(
				self.has("index.php") && !self.has("artisan"),
				"php -S 127.0.0.1:$PORT",
			),
			(
				self.has("mix.exs") && self.is_there("assets"),
				"mix phx.server",
			),
			(self.has("Trunk.toml"), "trunk serve"),
			(self.has("Dioxus.toml"), "dx serve"),
			(of_web.iter().any(|name| cargo.contains(name)), "cargo run"),
			(self.has("go.mod") && self.has("main.go"), "go run ."),
			(
				self.has("hugo.toml") || self.has("hugo.yaml"),
				"hugo server",
			),
			(self.has("gradlew") && java, "./gradlew bootRun"),
			(self.has("pom.xml") && java, "mvn spring-boot:run"),
		];
		let known = known.into_iter().filter(|(is, _)| *is);
		runs.extend(known.map(|(_, line)| line.to_owned()));
		runs.iter()
			.filter_map(|line| Run::read(line))
			.map(|run| self.run(run))
			.collect()
	}

	fn python(&self) -> Option<String> {
		let needs: String = ["pyproject.toml", "requirements.txt", "Pipfile"]
			.iter()
			.filter_map(|name| self.text(name))
			.collect::<String>()
			.to_lowercase();
		let python = if self.has("uv.lock") {
			"uv run python"
		} else if self.has("poetry.lock") {
			"poetry run python"
		} else if self.is_there(".venv/bin/python") {
			".venv/bin/python"
		} else {
			"python3"
		};
		if self.has("manage.py") {
			return Some(format!("{python} manage.py runserver"));
		}
		let module = ["main", "app", "server", "api"]
			.into_iter()
			.find(|name| self.has(&format!("{name}.py")))?;
		if needs.contains("fastapi") || needs.contains("starlette") {
			Some(format!("{python} -m uvicorn {module}:app --reload"))
		} else if needs.contains("flask") {
			Some(format!("{python} -m flask --app {module} run --debug"))
		} else if needs.contains("streamlit") {
			let quiet = "--server.headless=true";
			Some(format!("{python} -m streamlit run {module}.py {quiet}"))
		} else {
			None
		}
	}
}

#[cfg(test)]
mod tests {
	use std::fs;

	use super::*;

	#[test]
	fn what_the_person_writes_is_read_as_in_a_terminal() {
		let words = |text: &str| Run::read(text).map(|run| run.words);
		assert_eq!(
			words(r#" npm  run dev -- --name "two words" 'it''s' a\ b "" "#).unwrap(),
			[
				"npm",
				"run",
				"dev",
				"--",
				"--name",
				"two words",
				"its",
				"a b",
				""
			]
		);
		assert_eq!(
			words("PORT=1 npm start").unwrap(),
			["env", "PORT=1", "npm", "start"]
		);
		assert_eq!(words("  "), None);
		assert_eq!(words("npm 'run"), None);
		let run = Run::read(r#"a 'b c' "d'e" '' "#).unwrap();
		assert_eq!(Run::read(&run.to_string()), Some(run));
	}

	#[test]
	fn it_finds_what_starts_a_project() {
		let folder = tempfile::tempdir().unwrap();
		let write = |path: &str, text: &str| {
			let path = folder.path().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, text).unwrap();
		};
		let found = || {
			let found = find(folder.path());
			let say = |run: &Run| format!("{}> {run}", run.folder);
			found.iter().map(say).collect::<Vec<_>>()
		};
		assert_eq!(found(), Vec::<String>::new());
		write("index.html", "hi");
		assert_eq!(found(), ["> python3 -m http.server $PORT --bind 127.0.0.1"]);
		write(
			"package.json",
			r#"{"scripts": {"build": "x", "start": "x", "dev": "x"}, "devDependencies": {"vite": "1"}}"#,
		);
		assert_eq!(found(), ["> npm run dev", "> npm run start"]);
		write("pnpm-lock.yaml", "");
		write("apps/shop/package.json", r#"{"scripts": {"dev": "x"}}"#);
		write("api/requirements.txt", "FastAPI==1\n");
		write("api/main.py", "");
		let all = [
			"> pnpm run dev",
			"> pnpm run start",
			"api> python3 -m uvicorn main:app --reload",
			"apps/shop> pnpm run dev",
		];
		assert_eq!(found(), all);
		write(
			".claude/launch.json",
			r#"{"configurations": [{"name": "site", "runtimeExecutable": "npm", "runtimeArgs": ["run", "site"], "port": 4000, "env": {"A": "b c"}}]}"#,
		);
		let first = find(folder.path()).remove(0);
		assert_eq!(first.to_string(), "env 'A=b c' npm run site");
		assert_eq!(first.port, Some(4000));

		let install = before(folder.path(), &first).unwrap();
		assert_eq!(install.to_string(), "pnpm install --frozen-lockfile");
		fs::create_dir(folder.path().join("node_modules")).unwrap();
		assert_eq!(before(folder.path(), &first), None);
	}

	#[test]
	fn it_does_not_follow_a_link_out_of_the_project() {
		let (folder, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
		let package = other.path().join("package.json");
		fs::write(&package, r#"{"scripts": {"dev": "x"}}"#).unwrap();
		std::os::unix::fs::symlink(&package, folder.path().join("package.json")).unwrap();
		std::os::unix::fs::symlink(other.path(), folder.path().join("web")).unwrap();
		assert_eq!(find(folder.path()), []);
	}
}
