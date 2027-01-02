//! What a task leaves for its audit while it works: the files that change, the limits that act, and
//! what its agent hands in of its plan and of its work.

use std::{
	collections::HashMap,
	fs, io,
	os::unix::fs::MetadataExt,
	path::Path,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{Folders, Stage, apart, guard::Scene, remember};
use crate::{
	Changes, Entry, QuestionId, TaskId,
	agent::{Ask, AskKind, Choice, Now, Ran},
	audit::{BadHandIn, HandIn, Run, What, handed_in},
	engine::State,
	keys,
	plan::{Plan, PlanRule, PlanState, Reason},
	pulls::how_to_tell_others,
	review::ANSWERS_FILE,
};

/// What is known of the files that an agent hands in.
#[derive(Default)]
pub(super) struct HandedIn {
	plan: Option<Version>,
	audit: Option<Version>,
	memory: Option<Version>,
	answers: Option<Version>,
	/// When the agent came to rest, by its own clock: what it did in its turn is before.
	pub rested: Option<SystemTime>,
	/// The last time that what it changed was looked at.
	seen: Option<SystemTime>,
	/// It is not told again that something is missing until the person says something.
	pub told: bool,
	pub planner: Planner,
}

/// Whether the plan that was handed in is only the draft of the one that writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Planner {
	#[default]
	Away,
	/// It was asked for one, and has not begun.
	Asked,
	Plans,
}

/// What came of reading a plan.
enum Taken {
	Yes,
	/// The agent was told something, and so it does not rest yet.
	AndGoesOn,
	/// It is looked at again then.
	WhenItRests,
}

/// It is another file when it has another time or another size.
type Version = (SystemTime, u64);

/// A file that changed longer than this before the last look would have been seen in it.
const LONGEST_LOOK: Duration = Duration::from_secs(10);

/// When a file came to be what it is. One that is brought from elsewhere keeps the time it had there,
/// and the system notes apart when it was brought.
fn changed_at(file: &fs::Metadata) -> io::Result<SystemTime> {
	let brought = Duration::new(file.ctime().max(0) as u64, file.ctime_nsec() as u32);
	Ok(file.modified()?.max(UNIX_EPOCH + brought))
}

impl State {
	/// What an agent is told at the start of a task, whatever the person asks it.
	pub(super) fn instructions(&self, task: TaskId, private: &Path) -> String {
		let plan = self.plan_rule(task).instructions(private);
		let audit = HandIn::instructions(private);
		if self.is_of_others(task) {
			let rules = self.theirs_of(task).map(|theirs| theirs.rules.for_agent());
			let rules = rules.unwrap_or_default();
			let tell = how_to_tell_others(private);
			return format!(
				"{plan}\n\n{audit}\n\n{}\n\n{rules}\n\n{tell}",
				apart::INSTRUCTIONS
			);
		}
		let memory = self.data.world.task(task).map_or_else(String::new, |task| {
			remember::instructions(&self.data.bots.memory, task.project, private)
		});
		let keys = keys::INSTRUCTIONS.trim();
		let hosts = super::hosts::INSTRUCTIONS;
		format!("{plan}\n\n{audit}\n\n{memory}\n\n{keys}\n\n{hosts}")
	}

	/// The private folder of a task, where its agent hands things in.
	pub(crate) fn private_of(&self, task: TaskId) -> Option<std::path::PathBuf> {
		let tools = self.places.tools.as_ref()?;
		Some(Folders::new(tools.data.clone(), task).private)
	}

	/// What the agent ran that checks something.
	pub(super) fn note_runs(&mut self, task: TaskId, ran: Vec<Ran>) {
		if ran.is_empty() {
			return;
		}
		let (Some(at), Some(known)) = (self.copy_at(task), self.data.world.task(task)) else {
			return;
		};
		let private = Folders::new(at.data.clone(), task).private;
		let place = Scene::new(known.project, &at.copy, &private).place;
		let runs = ran.into_iter().filter_map(|ran| {
			let when = (ran.started, ran.ended);
			let run = Run::new(&ran.line, &place, when, ran.exit, &ran.output)?;
			Some((ran.ended, What::Ran(Arc::new(run))))
		});
		self.add_facts(task, runs.collect());
	}

	/// What the person says to a limit that asks. Anything that is not a yes is a no.
	pub(super) fn note_answer(&mut self, task: TaskId, question: QuestionId, text: &str) {
		let place = self.places.of.get(&task);
		let ask = place.and_then(|place| place.desk.ask.as_ref());
		let Some(Ask {
			limit: Some(hit),
			kind: AskKind::Permission { choices, .. },
			..
		}) = ask.filter(|ask| ask.question == question)
		else {
			return;
		};
		let conversation = self.data.conversations.get(&task);
		let asked = conversation.and_then(|conversation| {
			let mut last = conversation.entries.iter().rev();
			last.find_map(|entry| match &**entry {
				Entry::Question(asked) if asked.id == question => Some(asked),
				_ => None,
			})
		});
		let chosen = asked.and_then(|asked| asked.options.iter().position(|it| it == text));
		let choice = chosen.and_then(|at| choices.get(at));
		let yes = matches!(choice, Some(Choice::Yes | Choice::YesAlways));
		let hit = hit.clone();
		self.answer_limit(task, &hit, yes);
	}

	pub(crate) fn plan_rule(&self, task: TaskId) -> PlanRule {
		let project = self.data.world.task(task).map(|task| task.project);
		project
			.and_then(|project| self.harness(project).ok())
			.map_or_else(PlanRule::default, |harness| harness.plan)
	}

	/// Why a plan needs a yes.
	pub(crate) fn why_plan(&self, task: TaskId, plan: &Plan) -> Vec<Reason> {
		let reasons = plan.reasons(&self.plan_rule(task));
		if reasons.is_empty() {
			// It was asked for before the person changed what needs one.
			return plan.reasons(&PlanRule::default());
		}
		reasons
	}

	/// The plan that holds from now on.
	pub(crate) fn follow_plan(&self, task: TaskId, plan: &Arc<Plan>) {
		if let Some(place) = self.places.of.get(&task) {
			place.guard.change(|rules| rules.plan = Some(plan.clone()));
		}
	}

	pub(crate) fn is_at_work(&self, task: TaskId) -> bool {
		self.places.of.get(&task).is_some_and(|place| {
			matches!(
				place.desk.now,
				Now::Starting | Now::Working { .. } | Now::Asking | Now::Stopping
			)
		})
	}

	/// Notes the files that are not as they were, with the time of each, before `changes` takes the
	/// place of the ones that were known.
	pub(super) fn note_edits(&mut self, task: TaskId, changes: &Changes) {
		let Some(folder) = self.copy_folder(task).map(Path::to_owned) else {
			return;
		};
		self.load_review(task);
		let Some(review) = self.data.reviews.get(&task) else {
			return;
		};
		let noted: HashMap<&str, SystemTime> = review
			.facts
			.log
			.iter()
			.filter_map(|fact| match &fact.what {
				What::Edited { path } => Some((&**path, fact.at)),
				_ => None,
			})
			.collect();
		let known = self.data.changes.get(&task);
		let before: HashMap<&str, u64> = known
			.iter()
			.flat_map(|known| &known.files)
			.map(|file| (&*file.path, file.version))
			.collect();
		let now = SystemTime::now();
		let seen = self.places.of.get_mut(&task);
		let seen = seen.and_then(|place| place.handed.seen.replace(now));
		let mut edits = Vec::new();
		let mut note = |path: &str, is_new: bool| {
			let at = fs::symlink_metadata(folder.join(path)).and_then(|file| {
				if !is_new {
					return file.modified();
				}
				let at = changed_at(&file)?;
				// It came in a folder that was brought whole.
				let is_old = seen.is_some_and(|seen| at + LONGEST_LOOK < seen);
				Ok(if is_old { now } else { at })
			});
			let is_noted = match &at {
				Ok(at) if is_new => noted.get(path) == Some(at),
				Ok(at) => noted.get(path).is_some_and(|noted| noted >= at),
				Err(_) => !is_new && noted.contains_key(path),
			};
			if !is_noted {
				// The folder of one that was deleted changed then.
				let deleted = || {
					let mut folders = Path::new(path).ancestors().skip(1);
					folders.find_map(|it| fs::metadata(folder.join(it)).ok()?.modified().ok())
				};
				let at = at.ok().or_else(deleted).unwrap_or(now);
				let path = path.to_owned();
				edits.push((at, What::Edited { path }));
			}
		};
		for file in &changes.files {
			if before.get(&*file.path) != Some(&file.version) {
				note(&file.path, known.is_some());
			}
		}
		// One that is again as it was before the task has changed too.
		for path in before.keys() {
			if !changes.files.iter().any(|file| file.path == *path) {
				note(path, true);
			}
		}
		edits.sort_by_key(|(at, _)| *at);
		self.add_facts(task, edits);
	}

	/// Reads what the agent has handed in since the last time. Says whether it was told that something
	/// is missing, and so it does not rest yet.
	pub(super) fn read_hand_ins(&mut self, task: TaskId) -> bool {
		let Some(tools) = &self.places.tools else {
			return false;
		};
		let folder = Folders::new(tools.data.clone(), task).private;
		let Some(place) = self.places.of.get_mut(&task) else {
			return false;
		};
		let rests = matches!(place.desk.now, Now::Idle { trouble: None });
		// Without another, the draft is the plan.
		let has_planned = place.handed.planner == Planner::Plans && rests;
		let mut wrong = None;
		let plan = version(&folder, Plan::FILE);
		if plan.is_some() && (plan != place.handed.plan || has_planned) {
			match self.read_plan(task, &folder, rests) {
				Ok(Taken::Yes) => self.handed(task, |handed| handed.plan = plan),
				Ok(Taken::AndGoesOn) => {
					self.handed(task, |handed| handed.plan = plan);
					return true;
				}
				// While it works, it may not have finished writing it.
				Ok(Taken::WhenItRests) => {}
				Err(_) if !rests => {}
				Err(bad) => {
					self.handed(task, |handed| handed.plan = plan);
					wrong = Some((bad, Plan::FILE));
				}
			}
		}
		let answers = version(&folder, ANSWERS_FILE);
		if answers.is_some()
			&& self.places.of.get(&task).map(|place| place.handed.answers) != Some(answers)
		{
			match self.take_answers(task, &folder) {
				// While it works, it may not have finished writing it.
				Err(_) if !rests => {}
				taken => {
					self.handed(task, |handed| handed.answers = answers);
					if let Err(bad) = taken {
						wrong.get_or_insert((bad, ANSWERS_FILE));
					}
				}
			}
		}
		if !rests {
			return false;
		}
		let audit = version(&folder, HandIn::FILE);
		if let Some((at, _)) = audit
			&& self.places.of.get(&task).map(|place| place.handed.audit) != Some(audit)
		{
			self.handed(task, |handed| handed.audit = audit);
			if let Err(bad) = self.read_audit(task, &folder, at) {
				wrong.get_or_insert((bad, HandIn::FILE));
			}
		}
		let memory = version(&folder, remember::FILE);
		// Who leaves it has read what strangers wrote, and it would be told to every other agent.
		if memory.is_some()
			&& !self.is_of_others(task)
			&& self.places.of.get(&task).map(|place| place.handed.memory) != Some(memory)
		{
			self.handed(task, |handed| handed.memory = memory);
			if let Err(bad) = self.read_lessons(task, &folder) {
				wrong.get_or_insert((bad, remember::FILE));
			}
		}
		self.ask_for_hand_in(task, &folder, wrong)
	}

	fn handed(&mut self, task: TaskId, change: impl FnOnce(&mut HandedIn)) {
		if let Some(place) = self.places.of.get_mut(&task) {
			change(&mut place.handed);
		}
	}

	/// The person said something: what was missing before it does not count, and what will be does.
	pub(super) fn expect_hand_ins(&mut self, task: TaskId) {
		self.handed(task, |handed| (handed.rested, handed.told) = (None, false));
		if let Some(place) = self.places.of.get_mut(&task) {
			place.finish.expect();
			place.results.expect();
			place.kept.rounds.begin_again();
			place.visits.round.begin_again();
		}
	}

	/// The person stopped it, so it is left alone.
	pub(super) fn expect_nothing(&mut self, task: TaskId) {
		self.handed(task, |handed| handed.told = true);
		if let Some(place) = self.places.of.get_mut(&task) {
			place.finish.expect_nothing();
			place.kept.rounds.stop();
			place.kept.calls.clear();
		}
		self.end_visit(task);
	}

	fn read_plan(&mut self, task: TaskId, folder: &Path, rests: bool) -> Result<Taken, BadHandIn> {
		let json = handed_in(folder, Plan::FILE)?;
		let before = self.plan(task);
		let plan = Plan::read(&json, before.as_deref(), &self.plan_rule(task))?;
		if self.is_for_planner(task, &plan, before.as_deref()) {
			// It holds already, and the person sees the one that comes.
			self.follow_plan(task, &Arc::new(plan));
			if !rests {
				return Ok(Taken::WhenItRests);
			}
			self.hand_to_planner(task, folder);
			return Ok(Taken::AndGoesOn);
		}
		let place = self.places.of.get(&task);
		let has_planner = place.is_some_and(|place| place.handed.planner != Planner::Away);
		if has_planner && !rests {
			return Ok(Taken::WhenItRests);
		}
		self.handed(task, |handed| handed.planner = Planner::Away);
		let goes_on = has_planner && plan.state == PlanState::Free;
		if before.is_none_or(|before| *before != plan) {
			self.set_plan(task, plan);
		}
		if goes_on {
			self.go_on_without_a_yes(task);
			return Ok(Taken::AndGoesOn);
		}
		Ok(Taken::Yes)
	}

	fn read_audit(&mut self, task: TaskId, folder: &Path, at: SystemTime) -> Result<(), BadHandIn> {
		self.load_review(task);
		let review = self.data.reviews.get(&task);
		let is_known = review.is_some_and(|review| {
			let is_it = |what: &What| matches!(what, What::HandedIn(_));
			let mut log = review.facts.log.iter();
			log.any(|fact| fact.at == at && is_it(&fact.what))
		});
		if !is_known {
			let told = HandIn::read(&handed_in(folder, HandIn::FILE)?)?;
			self.add_fact(task, at, What::HandedIn(Arc::new(told)));
		}
		Ok(())
	}

	/// Tells the agent once what it has to hand in and did not, or is not as it has to be.
	fn ask_for_hand_in(
		&mut self,
		task: TaskId,
		folder: &Path,
		wrong: Option<(BadHandIn, &str)>,
	) -> bool {
		let wrong = match wrong {
			Some((bad, file)) => Some(bad.for_agent(&folder.join(file).display().to_string())),
			None => self.owes_audit(task).then(|| {
				let file = folder.join(HandIn::FILE);
				format!(
					"{} does not tell what you changed last. Write it as you were told at the start, \
					 and end your turn with one short line.",
					file.display()
				)
			}),
		};
		let (Some(wrong), Some(place)) = (wrong, self.places.of.get_mut(&task)) else {
			return false;
		};
		let Stage::On(session) = &place.stage else {
			return false;
		};
		if place.handed.told || place.desk.unsent > 0 || place.kept.unfinished {
			return false;
		}
		place.handed.told = true;
		session.note(wrong);
		true
	}

	/// The agent changed something and its audit does not say it.
	fn owes_audit(&self, task: TaskId) -> bool {
		let Some(rested) = self
			.places
			.of
			.get(&task)
			.and_then(|place| place.handed.rested)
		else {
			return false;
		};
		let conversation = self.data.conversations.get(&task);
		// It waits for the person, and has not finished.
		if conversation.is_some_and(|it| it.open_question().is_some()) || self.plan_waits(task) {
			return false;
		}
		let changes = self.data.changes.get(&task);
		let Some(review) = self.data.reviews.get(&task) else {
			return false;
		};
		changes.is_some_and(|changes| !changes.files.is_empty())
			&& review.facts.is_behind()
			// What the person changes by hand later is not for the agent to tell.
			&& review
				.facts
				.log
				.iter()
				.all(|fact| !matches!(fact.what, What::Edited { .. }) || fact.at <= rested)
	}

	pub(super) fn plan_waits(&self, task: TaskId) -> bool {
		let plan = self.data.reviews.get(&task).and_then(|it| it.plan.as_ref());
		plan.is_some_and(|plan| plan.state == PlanState::Waiting)
	}
}

fn version(folder: &Path, name: &str) -> Option<Version> {
	let file = fs::symlink_metadata(folder.join(name)).ok()?;
	Some((file.modified().ok()?, file.len()))
}
