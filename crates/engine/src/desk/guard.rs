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
const NO_SHELL: &str = "Your shell is off in this project, because its code is of people that nobody here knows. Use the tool `run` of astreo: it runs the command in another box, in the same folder.";
const NO_WAY_OUT: &str = "In this project you only see its copy and what you hand in. Go on without anything from outside.";
const NO_UNKNOWN: &str = "This tool is off in this project. Go on without it.";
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
	/// The box where the code of the project runs, when it is of others.
	pub apart: Option<Place>,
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
			apart: None,
		}
	}

	/// The project is of others, and what it brings runs in a box with this private folder.
	pub fn apart_in(mut self, folder: Option<PathBuf>) -> Self {
		self.apart = folder.map(|folder| Place {
			home: folder.join("home"),
			writable: vec![folder],
			..self.place.clone()
		});
		self
	}

	pub fn plans_in(mut self, folder: Option<PathBuf>) -> Self {
		self.place.writable.extend(folder.clone());
		self.plans = folder;
		self
	}
}

impl Scene {
	/// What the agent can't do by itself in a project of others, whatever the person allows. It may be
	/// doing what the project tells it, and at its side is its own sign-in.
	fn keeps_from(&self, attempt: &Attempt) -> Option<&'static str> {
		match attempt {
			Attempt::Run(_) => Some(NO_SHELL),
			Attempt::Read(file) | Attempt::Write(file) | Attempt::Delete(file) => {
				let file = path::join(Some(&self.place.folder), file)
					.filter(|_| !file.starts_with('~'))
					.map(|file| path::real(&file));
				let is_inside = file.is_some_and(|file| {
					file.starts_with(path::real(&self.place.copy)) || self.is_handed_in(&file)
				});
				(!is_inside).then_some(NO_WAY_OUT)
			}
			_ => None,
		}
	}

	/// What it hands in, such as a plan, is not a change of the project. Its home is not that: each
	/// shell it opens begins with what is there.
	fn is_handed_in(&self, file: &Path) -> bool {
		let is_in = |folder: &Path| file.starts_with(path::real(folder));
		self.plans.as_deref().is_some_and(is_in) || is_in(&self.private) && !is_in(&self.place.home)
	}
}

impl Guard {
	pub fn look<T>(&self, look: impl FnOnce(&Rules) -> T) -> T {
		look(&self.0.lock().unwrap_or_else(PoisonError::into_inner))
	}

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

	/// What is against a command in the other box, whoever let it through before.
	pub fn against(&self, scene: &Scene, line: &str) -> Option<String> {
		let (Some(harness), Some(place)) = (&self.harness, &scene.apart) else {
			return Some(NO_LIMITS.into());
		};
		let verdict = harness.judge(place, &Attempt::Run(line.to_owned()));
		(verdict.act() == Some(Act::Stop))
			.then(|| verdict.for_agent().unwrap_or_else(|| NO_HIT.into()))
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
		let run;
		let (place, attempt) = match (action, &scene.apart) {
			(Action::Search(_), _) if self.searches => return (Ruling::Go, None),
			(Action::Search(_), _) | (Action::Unknown, None) => return (Ruling::Ask(None), None),
			(Action::Unknown, Some(_)) | (Action::Apart(_), None) => {
				return (stop(NO_UNKNOWN.into()), None);
			}
			(Action::Apart(line), Some(apart)) => {
				run = Attempt::Run(line.clone());
				(apart, &run)
			}
			(Action::Try(attempt), None) => (&scene.place, attempt),
			(Action::Try(attempt), Some(_)) => {
				if let Some(why) = scene.keeps_from(attempt) {
					return (stop(why.into()), None);
				}
				(&scene.place, attempt)
			}
		};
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
			Attempt::Write(file) => path::join(Some(&scene.place.folder), file)
				.is_some_and(|file| scene.is_handed_in(&path::real(&file))),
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
					apart: None,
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
	fn in_a_project_of_others_it_runs_nothing_and_sees_only_the_copy() {
		let mut trial = Trial::new();
		let account = trial.computer.folder.join("account");
		let apart = trial.computer.folder.join("apart");
		trial.scene = trial
			.scene
			.plans_in(Some(account.join("plans")))
			.apart_in(Some(apart));
		let sign_in = account.join(".credentials.json");
		let sign_in = sign_in.to_str().unwrap();
		let read = |file: &str| Action::Try(Attempt::Read(file.into()));
		for mode in [Mode::Free, Mode::Careful, Mode::Plan] {
			assert!(stopped(&trial.run("ls", mode)));
			assert!(stopped(&trial.rule(read(sign_in), mode)));
			assert!(stopped(&trial.rule(read("/"), mode)));
			assert!(stopped(&trial.rule(read("~/.claude"), mode)));
			assert!(stopped(&trial.write(sign_in, mode)));
			assert!(stopped(&trial.rule(Action::Unknown, mode)));
			assert_eq!(trial.rule(read("src/a.ts"), mode), Ruling::Go);
		}
		let plan = trial.scene.private.join(Plan::FILE);
		assert_eq!(trial.write(plan.to_str().unwrap(), Mode::Free), Ruling::Go);
		let apart = |line: &str| Action::Apart(line.into());
		assert_eq!(trial.rule(apart("npm test"), Mode::Free), Ruling::Go);
		assert_eq!(
			trial.rule(apart("npm test"), Mode::Careful),
			Ruling::Ask(None)
		);
		let publish = "git push origin main";
		assert!(stopped(&trial.rule(apart(publish), Mode::Free)));
		assert!(trial.rules.against(&trial.scene, publish).is_some());
		assert_eq!(trial.rules.against(&trial.scene, "npm test"), None);
	}

	#[test]
	fn the_other_box_is_only_for_projects_of_others() {
		let mut trial = Trial::new();
		let apart = Action::Apart("ls".into());
		assert!(stopped(&trial.rule(apart, Mode::Free)));
		assert_eq!(trial.rule(Action::Unknown, Mode::Free), Ruling::Ask(None));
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
