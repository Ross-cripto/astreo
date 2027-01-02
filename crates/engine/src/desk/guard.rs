//! Who looks at each thing that the agent of a task is about to do, before it does it: what the
//! person said in the harness, in the plan, and in how much the agent can do without asking.

use std::{
	path::{Path, PathBuf},
	sync::{Arc, Mutex, PoisonError},
};

use crate::{
	Changes, GitError, ProjectId, WorkCopy,
	agent::{Action, Judge, Mode, Ruling},
	limits::{self, Act, Attempt, Harness, Hit, Place, path},
	plan::Plan,
};

const NO_LIMITS: &str = "Astreo could not read the limits of the person, so nothing can be done. End your turn and say so.";
const NO_COMMIT: &str = "Astreo could not read what this commit would add, so it was stopped. Do not try another way. Go on without it, or say so.";
const NO_HIT: &str =
	"Stopped by a limit of the person. Go on without it, or say what you need it for.";

/// The engine changes what it looks at while the agent works.
#[derive(Clone, Default)]
pub(super) struct Guard(Arc<Mutex<Rules>>);

/// What holds in a task now.
#[derive(Default)]
pub(super) struct Rules {
	/// Nothing when it could not be read: then nothing is done, because nobody knows what holds.
	pub harness: Option<Harness>,
	pub plan: Option<Arc<Plan>>,
	/// It can look for things in the web without asking.
	pub searches: bool,
	/// The files of the task that have changed, from its copy.
	changed: Vec<String>,
	/// The ones it was let to change and that nobody has seen changed yet.
	let_through: Vec<String>,
}

/// Where the task works, which does not change while its agent runs.
pub(super) struct Scene {
	pub place: Place,
	/// Where the agent leaves what it hands in.
	pub private: PathBuf,
	/// Where it writes the plan that it shows before it starts.
	pub plans: Option<PathBuf>,
}

impl Scene {
	/// `private` is the folder of the task in the one of Astreo.
	pub fn new(project: ProjectId, copy: &WorkCopy, private: &Path) -> Self {
		let mut protected = vec!["main".to_owned(), "master".to_owned()];
		protected.extend(copy.onto.clone());
		Self {
			place: Place {
				project,
				copy: copy.root.clone(),
				folder: copy.folder.clone(),
				home: private.join("home"),
				writable: vec![private.to_owned()],
				branch: Some(copy.branch.clone()),
				protected,
			},
			private: private.to_owned(),
			plans: None,
		}
	}

	pub fn plans_in(mut self, folder: Option<PathBuf>) -> Self {
		self.place.writable.extend(folder.clone());
		self.plans = folder;
		self
	}
}

impl Guard {
	pub fn change(&self, change: impl FnOnce(&mut Rules)) {
		change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
	}

	/// `adds` gives what a commit made now would add, and `hit` is told each limit that acts.
	pub fn judge(
		&self,
		scene: Scene,
		adds: impl Fn() -> Result<String, GitError> + Send + Sync + 'static,
		hit: impl Fn(Hit) + Send + Sync + 'static,
	) -> Judge {
		let rules = self.0.clone();
		Judge::new(move |action, mode| {
			let added = match action {
				Action::Try(Attempt::Run(line)) if limits::commits(line, &scene.place) => {
					Some(adds())
				}
				_ => None,
			};
			let (ruling, acted) = rules
				.lock()
				.unwrap_or_else(PoisonError::into_inner)
				.rule(&scene, action, mode, added);
			if let Some(acted) = acted {
				hit(acted);
			}
			ruling
		})
	}
}

impl Rules {
	/// What the task has changed by now, in a copy where the project is in `folder`.
	pub fn see(&mut self, changes: &Changes, copy: &WorkCopy) {
		let inside = copy
			.folder
			.strip_prefix(&copy.root)
			.unwrap_or(Path::new(""));
		self.changed = changes
			.files
			.iter()
			.map(|file| inside.join(&file.path).to_string_lossy().into_owned())
			.collect();
		let changed = &self.changed;
		self.let_through.retain(|path| !changed.contains(path));
	}

	/// The agent rests: what it was let to change and did not, it will not.
	pub fn rest(&mut self) {
		self.let_through.clear();
	}

	fn rule(
		&mut self,
		scene: &Scene,
		action: &Action,
		mode: Mode,
		added: Option<Result<String, GitError>>,
	) -> (Ruling, Option<Hit>) {
		let stop = |why: String| Ruling::Stop { why };
		let Some(harness) = &self.harness else {
			return (stop(NO_LIMITS.into()), None);
		};
		let attempt = match action {
			Action::Search(_) if self.searches => return (Ruling::Go, None),
			Action::Search(_) => return (Ruling::Ask(None), None),
			Action::Try(attempt) => attempt,
		};
		let place = &scene.place;
		let touched: Vec<String> = self
			.changed
			.iter()
			.chain(&self.let_through)
			.cloned()
			.collect();
		if let Some(halt) = harness
			.plan
			.halts(self.plan.as_deref(), &touched, place, attempt)
		{
			return (stop(halt.for_agent(&scene.private)), None);
		}
		let mut verdict = harness.judge(place, attempt);
		match added {
			Some(Ok(text)) => {
				let said = harness.judge(place, &Attempt::Say(text));
				if said.act() > verdict.act() {
					verdict = said;
				}
			}
			Some(Err(_)) => return (stop(NO_COMMIT.into()), None),
			None => {}
		}
		let hit = verdict.hit().cloned();
		let ruling = match verdict.act() {
			Some(Act::Stop) => stop(verdict.for_agent().unwrap_or_else(|| NO_HIT.into())),
			Some(Act::Ask) => Ruling::Ask(hit.clone()),
			Some(Act::Warn) | None if self.is_free(scene, attempt, mode) => Ruling::Go,
			Some(Act::Warn) | None => Ruling::Ask(None),
		};
		if !matches!(ruling, Ruling::Stop { .. }) {
			self.let_through.extend(writes(attempt, place));
		}
		(ruling, hit)
	}

	/// The limits have nothing against it. Whether the person wants to be asked anyway.
	fn is_free(&self, scene: &Scene, attempt: &Attempt, mode: Mode) -> bool {
		if mode == Mode::Free {
			return true;
		}
		match attempt {
			Attempt::Read(_) => true,
			Attempt::Run(line) => limits::only_looks(line, &scene.place),
			// What it hands in, such as a plan, is not a change of the project. Its home is not that:
			// each shell it opens begins with what is there.
			Attempt::Write(file) => {
				path::join(Some(&scene.place.folder), file).is_some_and(|file| {
					let file = path::real(&file);
					let is_in = |folder: &Path| file.starts_with(path::real(folder));
					scene.plans.as_deref().is_some_and(is_in)
						|| is_in(&scene.private) && !is_in(&scene.place.home)
				})
			}
			Attempt::Reach { sends, .. } => self.searches && !sends,
			_ => false,
		}
	}
}

fn writes(attempt: &Attempt, place: &Place) -> Vec<String> {
	match attempt {
		Attempt::Run(line) => limits::writes(line, place),
		Attempt::Write(file) | Attempt::Delete(file) => {
			path::from_copy(file, place).into_iter().collect()
		}
		_ => Vec::new(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::limits::{Deed, tests::Computer};

	struct Trial {
		computer: Computer,
		rules: Rules,
		scene: Scene,
	}

	impl Trial {
		fn new() -> Self {
			let computer = Computer::new();
			let place = computer.place();
			let private = place.writable[0].clone();
			Self {
				computer,
				rules: Rules {
					harness: Some(Harness::default()),
					..Rules::default()
				},
				scene: Scene {
					place,
					private,
					plans: None,
				},
			}
		}

		fn rule(&mut self, action: Action, mode: Mode) -> Ruling {
			self.rules.rule(&self.scene, &action, mode, None).0
		}

		fn run(&mut self, line: &str, mode: Mode) -> Ruling {
			self.rule(Action::Try(Attempt::Run(line.into())), mode)
		}

		fn write(&mut self, file: &str, mode: Mode) -> Ruling {
			self.rule(Action::Try(Attempt::Write(file.into())), mode)
		}
	}

	fn stopped(ruling: &Ruling) -> bool {
		matches!(ruling, Ruling::Stop { .. })
	}

	#[test]
	fn without_limits_nothing_is_done() {
		let mut trial = Trial::new();
		trial.rules.harness = None;
		assert!(stopped(&trial.run("ls", Mode::Free)));
		assert!(stopped(&trial.rule(Action::Search("x".into()), Mode::Free)));
	}

	#[test]
	fn a_limit_holds_in_every_mode() {
		let mut trial = Trial::new();
		for mode in [Mode::Free, Mode::Careful, Mode::Plan] {
			assert!(stopped(&trial.run("git push origin main", mode)));
			assert!(stopped(&trial.run("rm -rf ~/Documents/../../x", mode)));
		}
	}

	#[test]
	fn careful_asks_for_what_changes_something() {
		let mut trial = Trial::new();
		assert_eq!(trial.write("src/a.ts", Mode::Free), Ruling::Go);
		assert_eq!(trial.write("src/b.ts", Mode::Careful), Ruling::Ask(None));
		assert_eq!(trial.run("npm test", Mode::Careful), Ruling::Ask(None));
		assert_eq!(trial.run("git status", Mode::Careful), Ruling::Go);
		let plan = trial.scene.private.join(Plan::FILE);
		assert_eq!(trial.write(plan.to_str().unwrap(), Mode::Plan), Ruling::Go);
		trial.scene.place.home = trial.scene.private.join("home");
		let home = trial.scene.place.home.join(".zshenv");
		assert_eq!(
			trial.write(home.to_str().unwrap(), Mode::Plan),
			Ruling::Ask(None)
		);
	}

	#[test]
	fn the_plan_it_shows_is_written_without_asking() {
		let mut trial = Trial::new();
		let account = trial.computer.folder.join("account");
		let file = |name: &str| account.join(name).to_string_lossy().into_owned();
		let plan = file("plans/quiet-river.md");
		assert!(stopped(&trial.write(&plan, Mode::Plan)));
		trial.scene = trial.scene.plans_in(Some(account.join("plans")));
		assert_eq!(trial.write(&plan, Mode::Plan), Ruling::Go);
		assert!(stopped(&trial.write(&file("settings.json"), Mode::Free)));
	}

	#[test]
	fn searching_is_what_the_person_says() {
		let mut trial = Trial::new();
		let search = || Action::Search("tamaños de papel".into());
		assert_eq!(trial.rule(search(), Mode::Free), Ruling::Ask(None));
		trial.rules.searches = true;
		assert_eq!(trial.rule(search(), Mode::Careful), Ruling::Go);
	}

	#[test]
	fn a_key_does_not_go_in_a_commit() {
		let mut trial = Trial::new();
		let commit = Action::Try(Attempt::Run("git commit -am listo".into()));
		let mut with = |added| {
			trial
				.rules
				.rule(&trial.scene, &commit, Mode::Free, Some(added))
		};
		assert_eq!(with(Ok("const pages = 2".into())).0, Ruling::Go);
		// In pieces, so that nobody takes this file for one with a key.
		let key = format!("TOKEN={}{}", "ghp_", "a8Kq2LmZ7xWc4VtB9nRy3PdF6gHjS5uE1oTi");
		let (ruling, hit) = with(Ok(key));
		assert!(stopped(&ruling));
		assert!(matches!(hit.unwrap().deed, Deed::Secret(_)));
		assert!(stopped(&with(Err(GitError::Gone)).0));
	}

	#[test]
	fn files_let_through_at_once_count_for_the_plan() {
		let mut trial = Trial::new();
		let free = (0..20)
			.take_while(|n| trial.write(&format!("src/{n}.ts"), Mode::Free) == Ruling::Go)
			.count();
		assert_eq!(free, trial.rules.harness.as_ref().unwrap().plan.files - 1);
		trial.rules.rest();
		assert_eq!(trial.write("src/one.ts", Mode::Free), Ruling::Go);
	}
}
