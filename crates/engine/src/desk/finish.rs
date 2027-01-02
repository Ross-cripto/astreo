//! What goes between the end of an agent and the person: the guardrails that are a program look at
//! what there is, the agent mends what does not hold, and the pull request is opened if the person lets
//! that be done alone.

use std::{
	collections::HashMap,
	fmt::Write,
	path::Path,
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	time::SystemTime,
};

use super::{
	Barrier, CopyAt, Place, Stage, Watch,
	bring::Folders,
	guard::Scene,
	script::{self, Look},
};
use crate::{
	GitError, Repository, TaskId, TaskState, Ticks, Update,
	agent::Now,
	agents::proof::files_of,
	audit::{Facts, Looked, What, short},
	engine::State,
	limits::{Act, Attempt, Check, Guardrail, GuardrailId, Measure, Name},
	others::words,
	permissions::library,
};

/// With a different failure each time it gets somewhere, but not for ever.
const MOST: u64 = 10;
/// It goes at the side of a name.
const LONGEST_NOW: usize = 40;

#[derive(Default)]
pub(super) struct Finish {
	step: Step,
	/// The agent did something, and nobody has looked at it.
	due: bool,
	/// The copy was read since the agent came to rest: who watches it may not have told the last change.
	read: bool,
	/// The agent was told that something does not hold, so it is looked at though nothing changed.
	again: bool,
	/// The person stopped it: it is left as it is.
	quiet: bool,
	/// The same for the pull request.
	opens: bool,
	/// Which look this is: what an older one finds out is for nobody.
	turn: u64,
	stop: Arc<AtomicBool>,
	left: Vec<Guardrail>,
	broken: Vec<Arc<Looked>>,
	/// What to tell the agent of a library that nobody approved.
	library: Option<String>,
	/// It was told once, and does not ask for it.
	library_told: bool,
	/// The files there were the last time it was looked at.
	looked: Vec<(String, u64)>,
	/// It held then.
	holds: bool,
	failures: HashMap<GuardrailId, Failure>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
	#[default]
	Rest,
	/// Until the copy is read.
	Reading,
	Looking,
	/// The agents that come by themselves are at it.
	Visited,
	/// Until the agent begins with what it was told.
	Told,
}

struct Failure {
	said: String,
	/// Times in a row with the same one.
	same: u64,
	all: u64,
}

impl Finish {
	pub fn is_busy(&self) -> bool {
		self.step != Step::Rest
	}

	pub fn is_quiet(&self) -> bool {
		self.quiet
	}

	pub fn is_reading(&self) -> bool {
		self.step == Step::Reading
	}

	/// There is something for the agent to begin with.
	pub fn has_told(&self) -> bool {
		self.step == Step::Told
	}

	/// What was being looked at is not as it was, or is gone.
	pub fn leave(&mut self) {
		self.stop.store(true, Ordering::Relaxed);
		if matches!(self.step, Step::Looking | Step::Visited) {
			// They have not seen it all.
			(self.again, self.holds) = (true, false);
		}
		self.turn += 1;
		self.step = Step::Rest;
		self.left.clear();
		self.broken.clear();
	}

	/// The agent works, or has worked since the last time it was heard.
	pub fn begin(&mut self) {
		if matches!(self.step, Step::Reading | Step::Looking | Step::Visited) {
			self.leave();
		}
		self.step = Step::Rest;
		self.read = false;
		(self.due, self.opens) = (!self.quiet, !self.quiet);
	}

	/// It was being looked at when Astreo or the task was closed.
	pub fn go_on(&mut self) {
		(self.due, self.again, self.opens) = (true, true, true);
		self.read = false;
	}

	/// Other agents look at it from now on. Gives which look it is.
	pub fn visited(&mut self) -> u64 {
		self.turn += 1;
		self.step = Step::Visited;
		self.turn
	}

	pub fn is_visited(&self) -> bool {
		self.step == Step::Visited
	}

	pub fn is_visited_at(&self, turn: u64) -> bool {
		self.is_visited() && self.turn == turn
	}

	/// The agent has something to begin with, and it is looked at again when it ends.
	pub fn tells(&mut self) {
		(self.step, self.again) = (Step::Told, true);
	}

	pub fn rests(&mut self) {
		self.step = Step::Rest;
	}

	/// The person said something: what failed before it does not count.
	pub fn expect(&mut self) {
		self.quiet = false;
		self.library_told = false;
		self.failures.clear();
	}

	pub fn expect_nothing(&mut self) {
		self.leave();
		self.quiet = true;
		(self.due, self.again, self.opens) = (false, false, false);
	}
}

impl State {
	/// Looks at what an agent that came to rest leaves, if nobody has. True while the task goes on.
	pub(super) fn finish(&mut self, task: TaskId) -> bool {
		let Some(place) = self.places.of.get_mut(&task) else {
			return false;
		};
		let finish = &mut place.finish;
		match place.desk.now {
			Now::Idle { trouble: None } => {}
			Now::Idle { .. } | Now::Gone { .. } => {
				finish.leave();
				self.leave_round(task);
				return false;
			}
			_ => return false,
		}
		if finish.is_busy() {
			// What it was told waits with it when a cap stops it.
			return !finish.has_told() || place.cap.is_none();
		}
		let due = finish.due;
		let is_up = matches!((&place.stage, &place.wall), (Stage::On(_), Barrier::Up(_)));
		if !due || !is_up || place.desk.unsent > 0 || !self.is_finished(task) {
			return false;
		}
		if self.reads_copy(task) {
			return true;
		}
		let files = self.data.changes.get(&task);
		let files = files.map_or_else(Vec::new, |changes| files_of(changes));
		if let Some(Place { finish, .. }) = self.places.of.get_mut(&task)
			&& !finish.again
			&& finish.looked == files
		{
			finish.due = false;
			return false;
		}
		let (Some(at), Some(project)) = (
			self.copy_at(task),
			self.data.world.task(task).map(|task| task.project),
		) else {
			return false;
		};
		let scripts = self.harness(project).map(|harness| {
			let all = harness.guardrails.into_iter();
			all.filter(|one| matches!(one.check, Check::Script(_) | Check::Ends(_)))
				.collect::<Vec<_>>()
		});
		let plan = self.plan(task);
		let halt = self
			.plan_rule(task)
			.halts_for_library(plan.as_deref())
			.map(|halt| halt.for_agent(&Folders::new(at.data.clone(), task).private));
		let Some(place) = self.places.of.get_mut(&task) else {
			return false;
		};
		let finish = &mut place.finish;
		(finish.due, finish.again) = (false, false);
		finish.looked = files;
		// Without knowing what has to hold nothing was done, so there is nothing to look at.
		finish.holds = scripts.is_ok();
		finish.left = scripts.unwrap_or_default();
		finish.left.reverse();
		finish.broken.clear();
		finish.library = None;
		if finish.left.is_empty() && halt.is_none() {
			self.end_results(task);
			return self.round(task);
		}
		finish.step = Step::Looking;
		finish.turn += 1;
		finish.stop = Arc::default();
		let turn = finish.turn;
		let Some(halt) = halt else {
			self.look_next(task, turn);
			return true;
		};
		self.work(
			"libraries",
			move || has_new_library(&at),
			move |state, is_new| {
				let Some(finish) = state.finish_at(task, turn) else {
					return;
				};
				match is_new {
					Ok(is_new) => finish.library = is_new.then_some(halt),
					// Nothing goes out without the person while nobody knows it.
					Err(error) => {
						finish.opens = false;
						state.tell(Update::Failed(crate::Failure::Changes(error)));
					}
				}
				state.look_next(task, turn);
			},
		);
		true
	}

	/// True while the copy is being read, if it was not since the agent came to rest.
	fn reads_copy(&mut self, task: TaskId) -> bool {
		let back = self.back();
		let Some(place) = self.places.of.get_mut(&task) else {
			return false;
		};
		let finish = &mut place.finish;
		match &place.watch {
			_ if finish.read => false,
			Watch::Off => false,
			// It goes on when it is there.
			Watch::Starting => true,
			Watch::On(watching) => {
				finish.turn += 1;
				finish.step = Step::Reading;
				let turn = finish.turn;
				watching.read_again(move |is_read| {
					back.apply(move |state| state.copy_read(task, Some(turn), is_read));
				});
				true
			}
		}
	}

	/// What the agent left is known, or can't be. Without a turn, it is for whoever waits for it.
	pub(super) fn copy_read(&mut self, task: TaskId, turn: Option<u64>, is_read: bool) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let finish = &mut place.finish;
		if finish.step != Step::Reading || turn.is_some_and(|turn| turn != finish.turn) {
			return;
		}
		finish.rests();
		finish.read = true;
		// What is not known is looked at.
		finish.again |= !is_read;
		self.carry_on(task);
	}

	/// Does what comes after the agent of a task, or leaves it to the person.
	pub(super) fn carry_on(&mut self, task: TaskId) {
		let stage = self.places.of.get(&task).map(|place| &place.stage);
		if matches!(stage, Some(Stage::On(_))) && !self.goes_on(task) {
			self.end_results(task);
			self.come_to_rest(task);
		}
	}

	fn finish_at(&mut self, task: TaskId, turn: u64) -> Option<&mut Finish> {
		let finish = &mut self.places.of.get_mut(&task)?.finish;
		(finish.turn == turn && finish.step == Step::Looking).then_some(finish)
	}

	/// It does not wait for the person, and no cap cut what it was doing.
	pub(super) fn is_finished(&self, task: TaskId) -> bool {
		let place = self.places.of.get(&task);
		let conversation = self.data.conversations.get(&task);
		place.is_some_and(|it| !it.kept.unfinished)
			&& !self.plan_waits(task)
			&& conversation.is_none_or(|it| it.open_question().is_none())
	}

	/// The agent changed something. What the person changes by hand later is theirs.
	fn has_edits(&self, task: TaskId) -> bool {
		let rested = self.places.of.get(&task).and_then(|it| it.handed.rested);
		let (Some(rested), Some(review)) = (rested, self.data.reviews.get(&task)) else {
			return false;
		};
		review
			.facts
			.log
			.iter()
			.any(|fact| matches!(fact.what, What::Edited { .. }) && fact.at <= rested)
	}

	fn look_next(&mut self, task: TaskId, turn: u64) {
		let Some(at) = self.copy_at(task) else {
			return;
		};
		let Some(finish) = self.finish_at(task, turn) else {
			return;
		};
		let Some(guardrail) = finish.left.pop() else {
			return self.looked_at_all(task);
		};
		let stop = finish.stop.clone();
		if let Check::Ends(kind) = guardrail.check {
			let review = self.data.reviews.get(&task);
			let run = review.map_or_else(|| Facts::default().ends(kind), |it| it.facts.ends(kind));
			let looked = Arc::new(Looked {
				guardrail: guardrail.id,
				name: guardrail.name,
				run: Arc::new(run),
				program: None,
				outdated: false,
			});
			return self.looked(task, turn, looked);
		}
		let (Check::Script(script), Some(Barrier::Up(walls))) = (
			guardrail.check,
			self.places.of.get(&task).map(|place| &place.wall),
		) else {
			return;
		};
		// What it looks at are the programs of the project, which it can put to work.
		let wall = Arc::downgrade(&walls.code);
		let look = Look {
			id: guardrail.id.clone(),
			script,
			scripts: Folders::new(at.data, task).scripts,
			folder: at.copy.folder,
			patience: script::PATIENCE,
		};
		let program = look.script.print();
		let (id, name) = (guardrail.id, guardrail.name);
		let doing = match &name {
			Name::Own(name) => name.clone(),
			Name::Starting(_) => look.script.file.clone(),
		};
		self.set_state(task, TaskState::Working { doing });
		self.work(
			"guardrail",
			move || look.run(&wall, &stop),
			move |state, run| {
				let Some(run) = run else {
					return;
				};
				let looked = Arc::new(Looked {
					guardrail: id,
					name,
					run: Arc::new(run),
					program: Some(program),
					outdated: false,
				});
				state.looked(task, turn, looked);
			},
		);
	}

	fn looked(&mut self, task: TaskId, turn: u64, looked: Arc<Looked>) {
		let Some(finish) = self.finish_at(task, turn) else {
			return;
		};
		if looked.is_good() {
			finish.failures.remove(&looked.guardrail);
		} else {
			finish.broken.push(looked.clone());
		}
		if looked.is_good()
			&& let Some(said) = looked.said()
		{
			self.say_now(&looked.guardrail, short(said, LONGEST_NOW));
		}
		self.add_fact(task, looked.run.ended, What::Looked(looked.clone()));
		self.look_next(task, turn);
	}

	/// Tells the agent what does not hold, or leaves it to the person when it can't get over it.
	fn looked_at_all(&mut self, task: TaskId) {
		let Some(project) = self.data.world.task(task).map(|task| task.project) else {
			return;
		};
		let harness = self.harness(project).ok();
		let of_others = self.is_of_others(task);
		let copy = self.copy_at(task).map(|at| at.copy);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let finish = &mut place.finish;
		let broken = std::mem::take(&mut finish.broken);
		let holds = broken.is_empty() && finish.library.is_none();
		finish.holds &= holds;
		let mut gives_up = false;
		let mut hits = Vec::new();
		for looked in &broken {
			let said = &looked.run.output;
			let failure = finish
				.failures
				.entry(looked.guardrail.clone())
				.or_insert_with(|| Failure {
					said: said.clone(),
					same: 0,
					all: 0,
				});
			failure.all += 1;
			failure.same = if script::same(&failure.said, said) {
				failure.same + 1
			} else {
				1
			};
			failure.said.clone_from(said);
			let (Some(harness), Some(copy)) = (&harness, &copy) else {
				continue;
			};
			let attempt = Attempt::Spend {
				of: Measure::SameFailure,
				amount: failure.same,
			};
			let place = Scene::new(project, copy, &copy.root).place;
			let verdict = harness.judge(&place, &attempt);
			gives_up |= failure.all >= MOST || verdict.act() >= Some(Act::Ask);
			hits.extend(verdict.hits);
		}
		let library = finish.library.take();
		let library_held = library.is_some() && finish.library_told;
		let mut told = String::new();
		if let Some(library) = library.filter(|_| !library_held) {
			finish.library_told = true;
			writeln!(told, "- {library}").expect("a string takes it");
		}
		for looked in &broken {
			let ends = harness.iter().flat_map(|harness| &harness.guardrails);
			let ends = ends.filter(|one| one.id == looked.guardrail);
			let how = ends.into_iter().find_map(|one| match one.check {
				Check::Ends(kind) => Some(format!("{kind:?}").to_lowercase()),
				_ => None,
			});
			let mut looked = looked.for_agent();
			if let Some(kind) = how {
				write!(
					looked,
					"\n\nIt holds when the {kind} of the whole project are seen to go well after your last \
					 change. Run them by themselves, with nothing around that hides what they say or how they end."
				)
				.expect("a string takes it");
			}
			let looked = if of_others {
				words::framed("Something that looks at your work does not hold.", &looked)
			} else {
				looked
			};
			writeln!(told, "{looked}").expect("a string takes it");
		}
		if !gives_up
			&& !told.is_empty()
			&& let Stage::On(session) = &place.stage
		{
			session.note(format!(
				"The project does not take your work yet:\n\n{told}\nMend it in the project: what looks at it is \
				 not there, and it is looked at again when you end. Then write your audit again, if you changed \
				 something, and end your turn with one short line."
			));
			finish.tells();
			(place.handed.rested, place.handed.told) = (None, false);
			if place.cap.is_some() {
				self.show_cap(task);
				self.follow_agent(task);
			}
			return;
		}
		finish.rests();
		let now = SystemTime::now();
		for hit in hits {
			self.add_fact(task, now, What::Limit { hit, allowed: None });
		}
		self.end_results(task);
		if !holds || !self.round(task) {
			self.come_to_rest(task);
		}
	}

	/// Nobody has anything else to do in the task: it is for the person.
	pub(super) fn come_to_rest(&mut self, task: TaskId) {
		if self.set_ready(task) {
			self.tell_conversation(task);
		}
		self.follow_agent(task);
		self.open_alone(task);
	}

	/// The person wants to know what the guardrails say now, though nothing may have changed.
	pub(crate) fn guard_again(&mut self, task: TaskId) {
		if let Some(place) = self.places.of.get_mut(&task) {
			place.finish.again = true;
		}
	}

	/// What its program said the last time goes at the side of a guardrail.
	fn say_now(&mut self, id: &GuardrailId, now: String) {
		if let Err(error) = self.set_now(id, now) {
			self.tell(Update::Failed(error.into()));
		}
	}

	/// Opens the pull request of a task that ended, or sends what is new to the one there is, if the
	/// person lets that be done without them. It goes the same way as with their press.
	pub(crate) fn open_alone(&mut self, task: TaskId) {
		let Some(place) = self.places.of.get(&task) else {
			return;
		};
		let rests = matches!(place.desk.now, Now::Idle { trouble: None })
			&& place.desk.unsent == 0
			&& !place.finish.is_busy()
			&& !place.visits.is_on();
		let Some(project) = self.data.world.task(task).map(|task| task.project) else {
			return;
		};
		let finish = &place.finish;
		if !finish.opens || !rests || !self.is_finished(task) {
			return;
		}
		if !self.permissions(project).opens_pull {
			// Letting it later is for what ends later.
			self.forget_opening(task);
			return;
		}
		// Only what was looked at goes out without the person.
		if finish.due || !finish.holds {
			return;
		}
		let looked = finish.looked.clone();
		let has_changes = self
			.data
			.changes
			.get(&task)
			.is_some_and(|changes| !changes.files.is_empty());
		let is_told = self.data.reviews.get(&task).is_some_and(|review| {
			let told = |what: &What| matches!(what, What::HandedIn(_));
			review.facts.log.iter().any(|fact| told(&fact.what)) && !review.facts.is_behind()
		});
		if has_changes && is_told && self.has_edits(task) && self.send_alone(task, looked) {
			self.forget_opening(task);
		}
	}

	/// It was found out whether the copy has something that the pull request does not.
	pub(crate) fn found_unsent(&mut self, task: TaskId, unsent: bool) {
		if unsent {
			self.open_alone(task);
		} else if !self.is_at_work(task) {
			// What the person changes by hand later is theirs to send.
			self.forget_opening(task);
		}
	}

	/// Whether it is not known yet if it opens one without the person.
	#[cfg(test)]
	pub(crate) fn may_open_alone(&self, task: TaskId) -> bool {
		self.places
			.of
			.get(&task)
			.is_some_and(|place| place.finish.opens)
	}

	fn forget_opening(&mut self, task: TaskId) {
		if let Some(place) = self.places.of.get_mut(&task) {
			place.finish.opens = false;
		}
	}
}

/// As git sees it now: who watches the copy may not have told the last change yet.
fn has_new_library(at: &CopyAt) -> Result<bool, GitError> {
	let repository = Repository::open(&at.project, &at.data.join("copies"))?;
	let changes = repository.changes(&at.copy, &Ticks::new())?;
	let inside = at.copy.folder.strip_prefix(&at.copy.root);
	let inside = inside.unwrap_or(Path::new(""));
	let lists = changes
		.files
		.iter()
		.filter(|file| library::is_list(&file.path))
		.map(|file| inside.join(&file.path).to_string_lossy().into_owned());
	Ok(library::in_copy(&at.copy.root, lists, |path| {
		repository.before(&at.copy, path).ok()?
	}))
}
