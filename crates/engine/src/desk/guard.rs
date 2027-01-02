//! Who looks at each thing that the agent of a task is about to do, before it does it: what the
//! person said in the harness, in the plan, and in how much the agent can do without asking.

use std::{
	path::{Path, PathBuf},
	sync::{Arc, Mutex, PoisonError, Weak},
};

use super::hosts;
use crate::{
	Changes, GitError, ProjectId, WorkCopy,
	agent::{Action, Judge, Known, Mode, Ruling},
	limits::{self, Act, Attempt, Harness, Hit, Place, Verdict, path},
	permissions::{
		library,
		web::{self, Starts},
	},
	plan::{Delicate, Plan},
	sandbox::{Enclosure, HostRule},
};

const NO_LIMITS: &str = "Astreo could not read the limits of the person, so nothing can be done. End your turn and say so.";
const NO_BOX: &str = "The task is closed, so nothing opens in it.";
const NO_COMMIT: &str = "Astreo could not read what this commit would add, so it was stopped. Do not try another way. Go on without it, or say so.";
const NO_SHELL: &str = "Your shell is off in this project, because its code is of people that nobody here knows. Use the tool `run` of astreo: it runs the command in another box, in the same folder.";
const NO_WAY_OUT: &str = "In this project you only see its copy and what you hand in. Go on without anything from outside.";
const NO_UNKNOWN: &str = "This tool is off in this project. Go on without it.";
const NO_HIT: &str =
	"Stopped by a limit of the person. Go on without it, or say what you need it for.";

const LOOKS_ONLY: &str = "You only look here, and nothing that you write gets to the task. Do not try another way: say what you would change.";
const LOOKS_WITHOUT_SHELL: &str =
	"You have no shell here but to read and to search. Go on without it.";
const NOBODY_ANSWERS: &str =
	"This needs a yes of the person, and nobody is here to give it. Go on without it.";
const NO_WAY_OUT_TO_LOOK: &str =
	"There is no internet here, nor anything else from outside. Go on with what you have.";

/// The engine changes what it looks at while the agent works.
#[derive(Clone, Default)]
pub(super) struct Guard(Arc<Mutex<Rules>>);

/// What holds in a task now.
#[derive(Default)]
pub(super) struct Rules {
	/// Nothing when it could not be read: then nothing is done, because nobody knows what holds.
	pub harness: Option<Harness>,
	pub plan: Option<Arc<Plan>>,
	/// It can look for things in the web, and read its pages, without asking.
	pub searches: bool,
	/// The same to put the web of the project to work.
	pub starts_web: bool,
	/// The hosts that the person did not want to open in this task.
	pub refused: Vec<HostRule>,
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
	/// The box where the person can open one more host for it to read its pages.
	pub wall: Option<Weak<Enclosure>>,
	/// A file of the copy as it was before the task, by its path from there.
	pub before: Before,
}

/// What an agent that only looks has, besides the rules of the task it looks at.
pub(super) struct Looks {
	/// The only file that it is asked to write.
	pub leaves: Option<PathBuf>,
	pub runs: bool,
	/// The project is of others.
	pub strange: bool,
}

pub(super) type Before = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What takes a moment to find out, and is found out before the rules are looked at.
#[derive(Default)]
struct Seen {
	/// What a commit would add, if it is one.
	added: Option<Result<String, GitError>>,
	/// The project has a library that it did not have before the task.
	new_library: bool,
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
			wall: None,
			before: Box::new(|_| None),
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

	/// Looks at the files where the project says which libraries it uses, if the task changed them.
	fn has_new_library(&self, lists: &[String]) -> bool {
		library::in_copy(&self.place.copy, lists, &self.before)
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
			Attempt::Reach { .. } => Some(NO_WAY_OUT),
			Attempt::Read(file) | Attempt::Write(file) | Attempt::Delete(file) => {
				let file = path::through(Some(&self.place.folder), file)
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
			let held = || rules.lock().unwrap_or_else(PoisonError::into_inner);
			let lists = held().lists(&scene.place, action);
			let seen = Seen {
				added,
				new_library: scene.has_new_library(&lists),
			};
			let (ruling, acted) = held().rule(&scene, action, mode, seen);
			if let Some(acted) = acted {
				hit(acted);
			}
			ruling
		})
	}
}

impl Guard {
	/// The same for an agent that only looks, in a copy that goes away. Nobody is there to answer it,
	/// so what would be asked is a no.
	pub fn judge_look(&self, scene: Scene, looks: Looks) -> Judge {
		let guard = self.clone();
		Judge::new(move |action, _| {
			let against = guard.look(|rules| rules.against_look(&scene, &looks, action));
			against.map_or(Ruling::Go, |why| Ruling::Stop { why })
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

	/// What is against something that an agent that only looks is about to do. The plan is not: it is
	/// about what changes, and nothing does.
	fn against_look(&self, scene: &Scene, looks: &Looks, action: &Action) -> Option<String> {
		let Some(harness) = &self.harness else {
			return Some(NO_LIMITS.into());
		};
		let place = &scene.place;
		let attempt = match action {
			Action::Try(attempt) => attempt,
			Action::Search(_) => return Some(NO_WAY_OUT_TO_LOOK.into()),
			Action::Apart(_) | Action::Unknown => return Some(NO_UNKNOWN.into()),
		};
		let against = match attempt {
			Attempt::Write(file) => {
				let real = |file: &Path| path::real(file);
				let file = path::join(Some(&place.folder), file).map(|file| real(&file));
				let leaves = looks.leaves.as_deref().map(real);
				(file.is_none() || file != leaves).then_some(LOOKS_ONLY)
			}
			Attempt::Delete(_) => Some(LOOKS_ONLY),
			Attempt::Reach { .. } => Some(NO_WAY_OUT_TO_LOOK),
			Attempt::Run(_) if looks.strange => Some(LOOKS_WITHOUT_SHELL),
			Attempt::Run(line) if !looks.runs && !limits::only_looks(line, place) => {
				Some(LOOKS_WITHOUT_SHELL)
			}
			attempt if looks.strange => scene.keeps_from(attempt),
			_ => None,
		};
		if let Some(against) = against {
			return Some(against.into());
		}
		let verdict = harness.judge(place, attempt);
		if verdict.act() >= Some(Act::Ask) {
			return Some(verdict.for_agent().unwrap_or_else(|| NO_HIT.into()));
		}
		self.asks_first(place, attempt)
			.then(|| NOBODY_ANSWERS.into())
	}

	/// The files that say which libraries the project uses, if it matters now what they say: the task
	/// changed them, and the agent is about to do something more than change them again.
	fn lists(&self, place: &Place, action: &Action) -> Vec<String> {
		let asks = self
			.harness
			.as_ref()
			.is_some_and(|harness| harness.plan.touches.contains(&Delicate::Library));
		let goes_on = match action {
			Action::Try(Attempt::Run(line)) | Action::Apart(line) => {
				!limits::only_looks(line, place)
			}
			Action::Try(attempt @ (Attempt::Write(_) | Attempt::Delete(_))) => {
				writes(attempt, place)
					.iter()
					.any(|path| !library::is_list(path))
			}
			_ => false,
		};
		if !asks || !goes_on {
			return Vec::new();
		}
		let all = self.changed.iter().chain(&self.let_through);
		all.filter(|path| library::is_list(path)).cloned().collect()
	}

	fn rule(
		&mut self,
		scene: &Scene,
		action: &Action,
		mode: Mode,
		seen: Seen,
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
		if seen.new_library
			&& let Some(halt) = harness.plan.halts_for_library(self.plan.as_deref())
		{
			return (stop(halt.for_agent(&scene.private)), None);
		}
		let mut verdict = harness.judge(place, attempt);
		match seen.added {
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
			_ if self.asks_first(place, attempt) => Ruling::Ask(None),
			Some(Act::Warn) | None if self.is_free(scene, attempt, mode) => Ruling::Go,
			Some(Act::Warn) | None => Ruling::Ask(None),
		};
		let ruling = match attempt {
			Attempt::Reach { url, sends: false } => self.open_first(scene, url, ruling),
			_ => ruling,
		};
		if !matches!(ruling, Ruling::Stop { .. }) {
			self.let_through.extend(writes(attempt, place));
		}
		(ruling, hit)
	}

	/// What is known of a host that the agent asks for. `shared`: the yes can be for the whole project.
	pub fn look_at_host(
		&self,
		place: &Place,
		wall: Option<&Enclosure>,
		host: &HostRule,
		shared: bool,
	) -> Known {
		let Some(harness) = &self.harness else {
			return Known::Against(NO_LIMITS.into());
		};
		let Some(wall) = wall else {
			return Known::Against(NO_BOX.into());
		};
		let verdict = over_host(harness, place, host);
		if verdict.act() == Some(Act::Stop) {
			return Known::Against(verdict.for_agent().unwrap_or_else(|| NO_HIT.into()));
		}
		if wall.lets(host.name(), 443) {
			return Known::Open;
		}
		if self.refused.contains(host) {
			return Known::Against(hosts::refused(host));
		}
		let asks = verdict.hit().filter(|hit| hit.act == Act::Ask);
		Known::Ask {
			always: shared && asks.is_none(),
			limit: asks.cloned(),
		}
	}

	/// To read a page its host has to be open, so that is what the person is asked. One that can't be
	/// asked for is left to the wall, which does not let it through.
	fn open_first(&self, scene: &Scene, url: &str, ruling: Ruling) -> Ruling {
		let (Some(wall), Ruling::Go | Ruling::Ask(_), Ok(host)) =
			(&scene.wall, &ruling, HostRule::asked(url))
		else {
			return ruling;
		};
		// Who wants to be asked each time does not want it open for everything that comes.
		let shared = ruling == Ruling::Go;
		let wall = wall.upgrade();
		match self.look_at_host(&scene.place, wall.as_deref(), &host, shared) {
			Known::Open => ruling,
			Known::Against(why) => Ruling::Stop { why },
			Known::Ask { always, limit } => Ruling::Reach {
				host,
				address: url.to_owned(),
				always,
				limit,
			},
		}
	}

	/// The person wants to say yes to this each time, however much the agent does without asking.
	fn asks_first(&self, place: &Place, attempt: &Attempt) -> bool {
		match attempt {
			Attempt::Reach { sends: false, .. } => !self.searches,
			Attempt::Run(line) => !self.starts_web && web::starts(line, place) != Starts::Nothing,
			_ => false,
		}
	}

	/// The limits have nothing against it. Whether the person wants to be asked anyway.
	fn is_free(&self, scene: &Scene, attempt: &Attempt, mode: Mode) -> bool {
		if mode == Mode::Free {
			return true;
		}
		match attempt {
			Attempt::Read(_) => true,
			Attempt::Run(line) => {
				limits::only_looks(line, &scene.place)
					|| self.starts_web && web::starts(line, &scene.place) == Starts::Web
			}
			Attempt::Write(file) => path::join(Some(&scene.place.folder), file)
				.is_some_and(|file| scene.is_handed_in(&path::real(&file))),
			Attempt::Reach { sends, .. } => self.searches && !sends,
			_ => false,
		}
	}
}

/// What the limits say of opening a host. Once it is open anything can be sent there too, so one that
/// stops only that stops it. One that asks for it goes on asking each time.
pub(super) fn over_host(harness: &Harness, place: &Place, host: &HostRule) -> Verdict {
	let judge = |sends| {
		let url = format!("https://{}/", host.name());
		harness.judge(place, &Attempt::Reach { url, sends })
	};
	let sending = judge(true);
	if sending.act() == Some(Act::Stop) {
		sending
	} else {
		judge(false)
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
	use std::fs;

	use serde_json::json;

	use super::*;
	use crate::{
		limits::{Deed, GuardrailId, Proposal, Scope, tests::Computer},
		sandbox::Wall,
	};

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
					wall: None,
					before: Box::new(|_| None),
				},
			}
		}

		fn rule(&mut self, action: Action, mode: Mode) -> Ruling {
			let lists = self.rules.lists(&self.scene.place, &action);
			let seen = Seen {
				new_library: self.scene.has_new_library(&lists),
				..Seen::default()
			};
			self.rules.rule(&self.scene, &action, mode, seen).0
		}

		fn run(&mut self, line: &str, mode: Mode) -> Ruling {
			self.rule(Action::Try(Attempt::Run(line.into())), mode)
		}

		fn write(&mut self, file: &str, mode: Mode) -> Ruling {
			self.rule(Action::Try(Attempt::Write(file.into())), mode)
		}
	}

	#[test]
	fn who_only_looks_changes_nothing_and_goes_nowhere() {
		let trial = Trial::new();
		let leaves = trial.scene.private.join("findings.json");
		let against = |looks: &Looks, attempt: Attempt| {
			let action = Action::Try(attempt);
			trial.rules.against_look(&trial.scene, looks, &action)
		};
		let run = |line: &str| Attempt::Run(line.into());
		let write = |file: &Path| Attempt::Write(file.to_string_lossy().into_owned());
		let looks = |runs, strange| Looks {
			leaves: Some(leaves.clone()),
			runs,
			strange,
		};
		let runs = looks(true, false);
		assert_eq!(against(&runs, run("npm test")), None);
		assert_eq!(against(&runs, write(&leaves)), None);
		for no in [
			write(&trial.scene.private.join("audit.json")),
			write(&trial.scene.place.folder.join("a.rs")),
			Attempt::Delete("a.rs".into()),
			run("git push"),
			// It is asked to the person, and there is nobody.
			Attempt::Read(".env".into()),
		] {
			assert!(against(&runs, no.clone()).is_some(), "{no:?}");
		}
		let reads = looks(false, false);
		assert_eq!(against(&reads, run("git diff")), None);
		assert!(against(&reads, run("npm test")).is_some());
		assert!(against(&looks(true, true), run("git diff")).is_some());
		for action in [
			Action::Search("x".into()),
			Action::Apart("x".into()),
			Action::Unknown,
		] {
			let against = trial.rules.against_look(&trial.scene, &runs, &action);
			assert!(against.is_some());
		}

		let lost = Rules::default();
		let action = Action::Try(run("ls"));
		assert!(lost.against_look(&trial.scene, &runs, &action).is_some());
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
	fn reading_the_web_is_what_the_person_says() {
		let mut trial = Trial::new();
		let page = || {
			Action::Try(Attempt::Reach {
				url: "https://example.com/a".into(),
				sends: false,
			})
		};
		assert_eq!(trial.rule(page(), Mode::Free), Ruling::Ask(None));
		trial.rules.searches = true;
		assert_eq!(trial.rule(page(), Mode::Free), Ruling::Go);
	}

	#[test]
	fn a_page_of_a_closed_host_is_asked_for_by_its_host() {
		let mut trial = Trial::new();
		let place = &trial.scene.place;
		let wall = Wall::new(&place.copy, &place.writable[0]);
		let wall = Arc::new(Enclosure::raise(wall).unwrap());
		trial.scene.wall = Some(Arc::downgrade(&wall));
		let address = "https://docs.example.com/cards";
		let page = |sends| {
			let url = address.into();
			Action::Try(Attempt::Reach { url, sends })
		};
		let host = HostRule::asked(address).unwrap();
		let asks = |always, limit| Ruling::Reach {
			host: host.clone(),
			address: address.into(),
			always,
			limit,
		};
		// Who is asked for each page does not give one for always.
		assert_eq!(trial.rule(page(false), Mode::Free), asks(false, None));
		trial.rules.searches = true;
		assert_eq!(trial.rule(page(false), Mode::Careful), asks(true, None));

		let limit = |act: &str, sending: bool| {
			let gives = json!({ "reach": { "url": address, "sends": true } });
			let other = json!({ "reach": { "url": "https://example.org/", "sends": false } });
			let proposal = json!({
				"name": "Nothing of there",
				"area": "security",
				"limits": [{ "watch": { "host": { "like": ["docs.example.com"], "sending": sending } }, "act": act }],
				"examples": [{ "attempt": gives, "gives": act }, { "attempt": other }],
			});
			let id = GuardrailId("host".into());
			let proposal = Proposal::read(&proposal.to_string()).unwrap();
			proposal.keep(id, Scope::Everywhere, &trial.scene.place)
		};
		let limits = [
			limit("stop", false).unwrap(),
			limit("stop", true).unwrap(),
			limit("ask", false).unwrap(),
		];
		let mut ruled = limits.map(|limit| {
			let harness = trial.rules.harness.as_mut().unwrap();
			harness.guardrails.insert(0, limit);
			let ruling = trial.rule(page(false), Mode::Free);
			trial.rules.harness.as_mut().unwrap().guardrails.remove(0);
			ruling
		});
		assert!(matches!(&ruled[0], Ruling::Stop { .. }), "{ruled:?}");
		// Once it is open, what is sent there can not be seen.
		assert!(matches!(&ruled[1], Ruling::Stop { .. }), "{ruled:?}");
		let Ruling::Reach { always, limit, .. } = &mut ruled[2] else {
			panic!("{ruled:?}");
		};
		assert!(!*always && limit.is_some());

		trial.rules.refused.push(host.clone());
		let refused = trial.rule(page(false), Mode::Free);
		assert!(matches!(refused, Ruling::Stop { .. }));
		wall.open_host(host.clone());
		assert_eq!(trial.rule(page(false), Mode::Free), Ruling::Go);
		drop(wall);
		let without = trial.rule(page(false), Mode::Free);
		assert!(matches!(without, Ruling::Stop { .. }));
	}

	#[test]
	fn the_web_of_the_project_starts_when_the_person_lets_it() {
		let mut trial = Trial::new();
		let scripts = r#"{ "scripts": { "dev": "vite --port 3000", "look": "npm run dev", "test": "vitest" } }"#;
		fs::write(trial.scene.place.copy.join("package.json"), scripts).unwrap();
		for line in [
			"npm run dev",
			"npm run look",
			"npx vite &",
			"sleep 1; npm run dev",
			"bash -c 'npm run dev'",
		] {
			assert_eq!(trial.run(line, Mode::Free), Ruling::Ask(None), "{line}");
			trial.rules.starts_web = true;
			assert_eq!(trial.run(line, Mode::Free), Ruling::Go, "{line}");
			assert_eq!(trial.run(line, Mode::Careful), Ruling::Go, "{line}");
			trial.rules.starts_web = false;
		}
		assert_eq!(trial.run("npm test", Mode::Free), Ruling::Go);
		// What goes with it is asked for as always.
		trial.rules.starts_web = true;
		assert_eq!(
			trial.run("npm run dev && npm test", Mode::Careful),
			Ruling::Ask(None)
		);
	}

	#[test]
	fn a_new_library_needs_a_plan() {
		let mut trial = Trial::new();
		for line in [
			"npm install zod",
			"pnpm add -D zod",
			"cargo add serde",
			"pip install flask",
		] {
			assert!(stopped(&trial.run(line, Mode::Free)), "{line}");
		}
		for line in [
			"npm install",
			"npm ci",
			"pip install -r requirements.txt",
			"cargo build",
		] {
			assert_eq!(trial.run(line, Mode::Free), Ruling::Go, "{line}");
		}
		trial.rules.harness.as_mut().unwrap().plan.touches.clear();
		assert_eq!(trial.run("npm install zod", Mode::Free), Ruling::Go);
	}

	#[test]
	fn a_library_written_by_hand_stops_what_comes_next() {
		let mut trial = Trial::new();
		let list = trial.scene.place.copy.join("package.json");
		let with = |names: &str| format!(r#"{{ "scripts": {{}}, "dependencies": {{ {names} }} }}"#);
		let before = with(r#""react": "19.0.0""#);
		trial.scene.before = Box::new(move |_| Some(before.clone()));

		assert_eq!(trial.write("package.json", Mode::Free), Ruling::Go);
		fs::write(&list, with(r#""react": "19.1.0""#)).unwrap();
		assert_eq!(trial.write("src/a.ts", Mode::Free), Ruling::Go);

		fs::write(&list, with(r#""react": "19.0.0", "zod": "4""#)).unwrap();
		assert!(stopped(&trial.write("src/a.ts", Mode::Free)));
		assert!(stopped(&trial.run("npm install", Mode::Free)));
		// Nor can it be where it is not read.
		fs::remove_file(&list).unwrap();
		std::os::unix::fs::symlink("other.json", &list).unwrap();
		assert!(stopped(&trial.run("npm install", Mode::Free)));
		assert_eq!(trial.run("git status", Mode::Free), Ruling::Go);
		// It can take it out again.
		assert_eq!(trial.write("package.json", Mode::Free), Ruling::Go);

		let plan = Plan {
			version: 1,
			parts: Vec::new(),
			leaves: String::new(),
			proof: String::new(),
			files: Vec::new(),
			touches: vec![Delicate::Library],
			state: crate::plan::PlanState::Approved,
			comments: Vec::new(),
		};
		trial.rules.plan = Some(Arc::new(plan));
		assert_eq!(trial.run("npm install", Mode::Free), Ruling::Go);
	}

	#[test]
	fn each_thing_that_needs_a_plan_is_what_the_person_says() {
		for (delicate, file) in [
			(Delicate::Data, "db/schema.sql"),
			(Delicate::Payments, "src/payments/card.ts"),
			(Delicate::SignIn, "src/auth/session.ts"),
		] {
			let mut trial = Trial::new();
			assert!(stopped(&trial.write(file, Mode::Free)), "{file}");
			let plan = &mut trial.rules.harness.as_mut().unwrap().plan;
			plan.touches.retain(|known| *known != delicate);
			assert_eq!(trial.write(file, Mode::Free), Ruling::Go, "{file}");
		}
		let mut trial = Trial::new();
		trial.rules.harness.as_mut().unwrap().plan.files = None;
		for file in 0..30 {
			assert_eq!(
				trial.write(&format!("src/{file}.ts"), Mode::Free),
				Ruling::Go
			);
		}
	}

	#[test]
	fn a_key_does_not_go_in_a_commit() {
		let mut trial = Trial::new();
		let commit = Action::Try(Attempt::Run("git commit -am listo".into()));
		let mut with = |added| {
			let seen = Seen {
				added: Some(added),
				..Seen::default()
			};
			trial.rules.rule(&trial.scene, &commit, Mode::Free, seen)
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
		let most = trial.rules.harness.as_ref().unwrap().plan.files.unwrap();
		assert_eq!(free, most - 1);
		trial.rules.rest();
		assert_eq!(trial.write("src/one.ts", Mode::Free), Ruling::Go);
	}
}
