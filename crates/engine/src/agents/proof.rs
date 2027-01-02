//! What can be proved of an agent of the person: what got away from it in the tasks that it looked at,
//! and what it found beside another one that saw the same. All of it happened in this Astreo and is in
//! the database. Where something is not known, nothing is said of it.

use std::{
	cmp::Reverse,
	collections::{HashMap, HashSet},
	sync::Arc,
	time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use super::{
	Escaped, Listing, Specialist, SpecialistId, Spotlight, ToTry, Trial, TrialRow, Witness,
};
use crate::{
	Changes, Concern, FileChange, GitError, Need, Note, Origin, ProjectId, Repository, StoreError,
	TaskId, TaskState, Ticks, Update, World,
	engine::State,
	forge::{CheckState, PullRequest},
	others::words,
	store::{Seen, Store},
};

/// In a task with more files than these, it is not kept what each agent saw.
const MOST_FILES: usize = 300;
/// Two agents that say that something is wrong this near, in lines, say the same.
const NEAR: u32 = 10;
/// One failure can get away from anybody.
const ENOUGH: usize = 2;
/// The tasks where one can be tried that are told.
const MOST_TASKS: usize = 8;
const LONGEST: usize = 200;
/// They are one failure of the task, however many of them failed.
const CHECKS: &str = "checks";

/// What an agent saw in a task and what it said of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Glance {
	/// What had changed, each file with the version it had.
	pub files: Vec<(String, u64)>,
	/// What was wrong for it when it ended.
	pub found: Vec<Fault>,
	pub seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Fault {
	pub what: String,
	/// A file and maybe a line, as the agent wrote them.
	pub place: Option<String>,
}

/// Something that got away from an agent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Escape {
	pub agent: SpecialistId,
	pub task: TaskId,
	pub project: ProjectId,
	pub title: String,
	pub proof: Proof,
	pub at: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Proof {
	pub what: String,
	pub by: Witness,
	/// The one that the checks looked at.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub commit: Option<String>,
}

/// What is only known while Astreo is open.
#[derive(Default)]
pub(crate) struct Proofs {
	/// The task that the person wants to see each agent of the market in.
	shown: HashMap<String, TaskId>,
	/// The last commit of each task whose checks failed, once it is known from whom that got away.
	failed: HashMap<TaskId, String>,
}

pub(crate) fn files_of(changes: &Changes) -> Vec<(String, u64)> {
	let files = changes.files.iter();
	files.map(|it| (it.path.clone(), it.version)).collect()
}

impl Glance {
	pub fn new(files: Vec<(String, u64)>, worked: Duration) -> Self {
		let seconds = worked.as_secs_f32().round().max(1.) as u32;
		Self {
			files,
			found: Vec::new(),
			seconds,
		}
	}

	/// The version of a file that it saw. A file without a version could not be read.
	fn version_of(&self, path: &str) -> Option<u64> {
		let known = self.files.iter().find(|(file, _)| file == path);
		known.map(|(_, version)| *version).filter(|it| *it != 0)
	}

	fn saw(&self, path: &str, version: u64) -> bool {
		version != 0 && self.version_of(path) == Some(version)
	}

	pub fn saw_all(&self, files: &[(String, u64)]) -> bool {
		!files.is_empty()
			&& files.len() == self.files.len()
			&& files.iter().all(|(path, version)| self.saw(path, *version))
	}

	/// The file of those that changed where something is, and its line.
	fn place_of(&self, fault: &Fault) -> Option<(&str, Option<u32>)> {
		let place = fault.place.as_deref()?.trim();
		let place = place.strip_prefix("./").unwrap_or(place);
		let (path, rest) = (self.files.iter())
			.filter_map(|(path, _)| Some((path.as_str(), place.strip_prefix(path.as_str())?)))
			.filter(|(_, rest)| {
				let next = rest.chars().next();
				next.is_none_or(|it| !it.is_alphanumeric() && !matches!(it, '/' | '.' | '-' | '_'))
			})
			.max_by_key(|(path, _)| path.len())?;
		let line = rest.split(|it: char| !it.is_ascii_digit());
		let line = line
			.filter(|it| !it.is_empty())
			.find_map(|it| it.parse().ok());
		Some((path, line))
	}

	/// True when nothing that it said can be about that file.
	fn is_silent_on(&self, path: &str) -> bool {
		let mut found = self.found.iter();
		found.all(|fault| self.place_of(fault).is_some_and(|(file, _)| file != path))
	}
}

type Looks = [(SpecialistId, Option<Glance>)];

/// From whom a failure in that version of a file got away: it was among what they saw, and in all the
/// times that they looked at the task they said nothing of that file.
fn missed(looks: &Looks, path: &str, version: u64) -> Vec<SpecialistId> {
	silent(
		looks,
		|glance| glance.saw(path, version),
		|glance| glance.is_silent_on(path),
	)
}

/// The same for what failed as a whole, which can be anywhere.
fn missed_all(looks: &Looks, files: &[(String, u64)]) -> Vec<SpecialistId> {
	silent(
		looks,
		|glance| glance.saw_all(files),
		|glance| glance.found.is_empty(),
	)
}

fn silent(
	looks: &Looks,
	saw: impl Fn(&Glance) -> bool,
	is_silent: impl Fn(&Glance) -> bool,
) -> Vec<SpecialistId> {
	let mut agents: Vec<SpecialistId> = Vec::new();
	for (agent, glance) in looks {
		if !agents.contains(agent) && glance.as_ref().is_some_and(&saw) {
			agents.push(*agent);
		}
	}
	// One that also said something that was not kept could have said this.
	agents.retain(|agent| {
		let mut of_it = looks.iter().filter(|(who, _)| who == agent);
		of_it.all(|(_, glance)| glance.as_ref().is_some_and(&is_silent))
	});
	agents
}

/// What one found beside another that saw the same files. First what only the new one saw.
fn rows(rival: &Glance, glance: &Glance) -> Vec<TrialRow> {
	let mut left: Vec<&Fault> = rival.found.iter().collect();
	let (mut alone, mut both) = (Vec::new(), Vec::new());
	for fault in &glance.found {
		let near = left.iter().enumerate().filter_map(|(n, other)| {
			let far = distance(rival.place_of(other), glance.place_of(fault));
			let far = if other.what == fault.what {
				Some(0)
			} else {
				far
			};
			Some((far?, n))
		});
		match near.min() {
			Some((_, n)) => {
				left.remove(n);
				both.push((fault, true, true));
			}
			None => alone.push((fault, false, true)),
		}
	}
	let left = left.into_iter().map(|fault| (fault, true, false));
	(alone.into_iter().chain(both).chain(left))
		.map(|(fault, rival, found)| TrialRow {
			text: fault.what.clone(),
			rival,
			found,
			shots: Vec::new(),
		})
		.collect()
}

/// How far two things are, when they can be the same one. Without a line they can be in all the file.
fn distance(a: Option<(&str, Option<u32>)>, b: Option<(&str, Option<u32>)>) -> Option<u32> {
	let ((file, line), (other, other_line)) = (a?, b?);
	let far = match (line, other_line) {
		(Some(line), Some(other)) => line.abs_diff(other),
		_ => NEAR,
	};
	(file == other && far <= NEAR).then_some(far)
}

/// The tasks where an agent of the market and the one it does the job of saw the same, the last one
/// first.
fn compared(
	rival: &Specialist,
	rivals: &[Seen],
	glances: &[Seen],
	trials: &[Seen],
) -> Vec<(TaskId, Trial)> {
	let of_trials = trials.iter().map(|seen| (seen, true));
	let mut all: Vec<_> = glances
		.iter()
		.map(|seen| (seen, false))
		.chain(of_trials)
		.collect();
	all.sort_by_key(|(seen, _)| Reverse(seen.at));
	let mut compared: Vec<(TaskId, Trial)> = Vec::new();
	for (seen, is_trial) in all {
		if compared.iter().any(|(task, _)| *task == seen.task) {
			continue;
		}
		let mut same = rivals.iter().filter(|it| it.task == seen.task);
		let Some(other) = same.find(|it| it.glance.saw_all(&seen.glance.files)) else {
			continue;
		};
		let rows = rows(&other.glance, &seen.glance);
		// Two that found nothing say nothing of each other, unless the person wanted to know.
		if rows.is_empty() && !is_trial {
			continue;
		}
		let trial = Trial {
			task: seen.title.clone(),
			rival: (rival.title.clone(), rival.face),
			rows,
			rival_seconds: other.glance.seconds,
			seconds: seen.glance.seconds,
		};
		compared.push((seen.task, trial));
	}
	compared
}

/// The agent of the market that the person should know of, if one is proved to be needed: the one that
/// does the job of the agent from which the most got away in one project.
fn spotlight(
	escapes: &[Escape],
	mine: &[Arc<Specialist>],
	market: &[Arc<Listing>],
	declined: &[String],
	world: &World,
) -> Option<Spotlight> {
	let mut places: Vec<((SpecialistId, ProjectId), Vec<&Escape>)> = Vec::new();
	for escape in escapes {
		let place = (escape.agent, escape.project);
		match places.iter_mut().find(|(known, _)| *known == place) {
			Some((_, escapes)) => escapes.push(escape),
			None => places.push((place, vec![escape])),
		}
	}
	places.retain(|(_, escapes)| escapes.len() >= ENOUGH);
	// They came with the last one first, and it stays so among those with as many.
	places.sort_by_key(|(_, escapes)| Reverse(escapes.len()));
	places.into_iter().find_map(|((agent, project), escapes)| {
		let from = mine.iter().find(|it| it.id == agent)?;
		let listing = market.iter().find(|listing| {
			listing.instead_of.is_some()
				&& listing.instead_of == from.listing
				&& !listing.added
				&& !declined.contains(&listing.key)
		})?;
		let project = world.project(project)?;
		let missed = escapes.into_iter().map(|escape| Escaped {
			task: escape.title.clone(),
			what: escape.proof.what.clone(),
			by: escape.proof.by.clone(),
		});
		Some(Spotlight {
			project: project.name.clone(),
			look: project.look,
			from: from.title.clone(),
			missed: missed.collect(),
			listing: listing.key.clone(),
			promise: None,
		})
	})
}

impl State {
	/// Tells again what is proved of the agents.
	pub(super) fn weigh_agents(&mut self) -> Result<(), StoreError> {
		let Some(store) = &self.store else {
			return Ok(());
		};
		let agents = &self.data.agents;
		let world = &self.data.world;
		let spotlight = spotlight(
			&store.escapes()?,
			&agents.mine,
			&agents.market,
			&store.declined()?,
			world,
		);
		let (mut shown, mut to_try) = (Vec::new(), Vec::new());
		for listing in &agents.market {
			let mine = |key: &str| {
				let mut mine = agents.mine.iter();
				mine.find(|mine| mine.listing.as_deref() == Some(key))
			};
			let Some(rival) = listing.instead_of.as_deref().and_then(mine) else {
				shown.push(None);
				continue;
			};
			let rivals = store.glances_of(rival.id)?;
			let glances =
				mine(&listing.key).map_or(Ok(Vec::new()), |it| store.glances_of(it.id))?;
			let mut compared = compared(rival, &rivals, &glances, &store.trials_of(&listing.key)?);
			let mut tasks: Vec<ToTry> = Vec::new();
			let tried = compared
				.iter()
				.map(|(task, trial)| (*task, &trial.task, true));
			let can_be_tried = listing.manual.only_looks();
			let mut known = HashSet::new();
			let others = rivals.iter().filter(|seen| {
				let is_last = known.insert(seen.task);
				can_be_tried && is_last && self.rests_as(seen.task, &seen.glance.files)
			});
			for (task, title, is_tried) in
				tried.chain(others.map(|seen| (seen.task, &seen.title, false)))
			{
				if tasks.len() < MOST_TASKS && tasks.iter().all(|known| known.task != task) {
					tasks.push(ToTry {
						listing: listing.key.clone(),
						task,
						title: title.clone(),
						is_tried,
					});
				}
			}
			to_try.extend(tasks);
			let wanted = self.proofs.shown.get(&listing.key);
			let wanted = compared.iter().position(|(task, _)| Some(task) == wanted);
			shown.push(match wanted {
				Some(at) => Some(compared.swap_remove(at).1),
				None => compared.into_iter().next().map(|(_, trial)| trial),
			});
		}
		let agents = &mut self.data.agents;
		for (listing, trial) in agents.market.iter_mut().zip(shown) {
			if listing.trial != trial {
				Arc::make_mut(listing).trial = trial;
			}
		}
		(agents.spotlight, agents.to_try) = (spotlight, to_try);
		Ok(())
	}

	/// The agent of a task has ended with it, and as far as it is known its files are still these.
	fn rests_as(&self, task: TaskId, files: &[(String, u64)]) -> bool {
		let Some(known) = self.data.world.task(task) else {
			return false;
		};
		let project = self.data.world.project(known.project);
		let changes = self.data.changes.get(&task);
		let ended = matches!(
			known.state,
			TaskState::Waiting(Need::Review { .. }) | TaskState::Sent | TaskState::Done
		);
		ended
			&& project.is_some_and(|project| project.origin != Origin::Others)
			&& changes.is_none_or(|changes| files_of(changes) == files)
	}

	/// What the agent that an agent of the market does the job of saw in a task the last time.
	pub(crate) fn seen_by_rival(&self, listing: &Listing, task: TaskId) -> Option<Glance> {
		let mut mine = self.data.agents.mine.iter();
		let rival =
			mine.find(|mine| mine.listing.is_some() && mine.listing == listing.instead_of)?;
		let seen = self.store.as_ref()?.glances_of(rival.id).ok()?;
		let seen = seen.into_iter().find(|seen| seen.task == task)?;
		Some(seen.glance)
	}

	/// The person wants to see an agent of the market in that task.
	pub(crate) fn show_trial(&mut self, listing: &str, task: TaskId) {
		self.proofs.shown.insert(listing.to_owned(), task);
	}

	pub(super) fn decline_agent(&mut self, listing: &str) {
		if let Some(store) = &self.store
			&& let Err(error) = store.decline(listing)
		{
			self.tell(Update::Failed(error.into()));
		}
	}

	/// An agent ended looking at a task by itself. `mended` is what it had found before and is not so
	/// any more.
	pub(crate) fn note_glance(
		&self,
		task: TaskId,
		who: &Specialist,
		glance: &Glance,
		mended: &[Fault],
	) {
		// Without it, it is not known what it saw, and nothing is said of it.
		if glance.files.is_empty() || glance.files.len() > MOST_FILES {
			return;
		}
		self.prove(task, |state, store| {
			store.keep_glance(who.id, task, glance)?;
			if mended.is_empty() {
				return Ok(());
			}
			let looks = store.looks_at(task)?;
			for fault in mended {
				let mut of_it = looks.iter().filter(|(agent, _)| *agent == who.id);
				let before = of_it.find_map(|(_, before)| {
					before
						.as_ref()
						.filter(|before| before.found.contains(fault))
				});
				let Some((before, (path, line))) =
					before.and_then(|before| Some((before, before.place_of(fault)?)))
				else {
					continue;
				};
				let Some(version) = before.version_of(path) else {
					continue;
				};
				// It was mended only if somebody changed something there.
				if glance.version_of(path) == Some(version) {
					continue;
				}
				let proof = Proof {
					what: fault.what.clone(),
					by: Witness::Agent(who.title.clone()),
					commit: None,
				};
				let what = format!("{}: {path}:{}", who.id.0, line.unwrap_or(0));
				let agents = missed(&looks, path, version);
				let touched = state.touched_by(task, path);
				state.got_away(store, task, &agents, &touched, &what, &proof)?;
			}
			Ok(())
		});
	}

	/// The person asks for changes in some lines of a task.
	pub(crate) fn note_asked(&self, task: TaskId, notes: &[Arc<Note>]) {
		let Some(changes) = self.data.changes.get(&task) else {
			return;
		};
		self.prove(task, |state, store| {
			let looks = store.looks_at(task)?;
			for note in notes {
				let Some(file) = changes.files.iter().find(|file| file.path == note.path) else {
					continue;
				};
				let proof = Proof {
					what: words::line(&note.text, LONGEST),
					by: Witness::Person,
					commit: None,
				};
				let line = note.lines.first().map_or(0, |line| line.number);
				let what = format!("note: {}:{line}", file.path);
				let agents = missed(&looks, &file.path, file.version);
				let touched = touched(file.clone());
				state.got_away(store, task, &agents, &touched, &what, &proof)?;
			}
			Ok(())
		});
	}

	/// GitHub told how the checks of a task are.
	pub(crate) fn note_checks(&mut self, task: TaskId, pull: &PullRequest) {
		let Some(failed) = pull.checks.iter().find(|it| it.state == CheckState::Failed) else {
			let is_well = |state| matches!(state, CheckState::Passed | CheckState::Skipped);
			if !pull.checks.is_empty() && pull.checks.iter().all(|check| is_well(check.state)) {
				self.proofs.failed.remove(&task);
				self.checks_were_right(task, &pull.head);
			}
			return;
		};
		if self.proofs.failed.get(&task) == Some(&pull.head) {
			return;
		}
		let looks = self
			.store
			.as_ref()
			.and_then(|store| store.looks_at(task).ok());
		if looks.is_none_or(|looks| looks.iter().all(|(_, glance)| glance.is_none())) {
			return;
		}
		let Some(at) = self.copy_at(task) else {
			return;
		};
		let proof = Proof {
			what: words::line(&failed.name, LONGEST),
			by: Witness::Checks,
			commit: Some(pull.head.clone()),
		};
		let (head, failed) = (pull.head.clone(), pull.head.clone());
		self.work(
			"what the checks saw",
			move || -> Result<Option<Vec<(String, u64)>>, GitError> {
				let repository = Repository::open(&at.project, &at.data.join("copies"))?;
				let now = repository.state(&at.copy)?;
				if now.files > 0 || now.head != head {
					return Ok(None);
				}
				Ok(Some(files_of(
					&repository.changes(&at.copy, &Ticks::new())?,
				)))
			},
			move |state, files| {
				// What they looked at is not here any more, or can't be read: nothing is known.
				let Ok(Some(files)) = files else {
					return;
				};
				state.prove(task, |state, store| {
					let agents = missed_all(&store.looks_at(task)?, &files);
					state.got_away(store, task, &agents, &[], CHECKS, &proof)
				});
				state.proofs.failed.insert(task, failed);
				state.tell_visits();
			},
		);
	}

	/// The same commit passes now, so what failed in it was not in the work.
	fn checks_were_right(&mut self, task: TaskId, head: &str) {
		self.prove(task, |_, store| {
			for escape in store.escapes()? {
				if escape.task == task && escape.proof.commit.as_deref() == Some(head) {
					store.forget_escape(escape.agent, task, CHECKS)?;
				}
			}
			Ok(())
		});
		self.tell_visits();
	}

	fn prove(&self, task: TaskId, prove: impl FnOnce(&Self, &Store) -> Result<(), StoreError>) {
		if let (Some(store), Some(_)) = (&self.store, self.data.world.task(task))
			&& let Err(error) = prove(self, store)
		{
			self.tell(Update::Failed(error.into()));
		}
	}

	/// Keeps it for those of them that are there for what was touched.
	fn got_away(
		&self,
		store: &Store,
		task: TaskId,
		agents: &[SpecialistId],
		touched: &[Concern],
		what: &str,
		proof: &Proof,
	) -> Result<(), StoreError> {
		let mine = self.data.agents.mine.iter();
		for agent in mine.filter(|it| agents.contains(&it.id) && it.answers_for(touched)) {
			store.add_escape(agent.id, task, what, proof, SystemTime::now())?;
		}
		Ok(())
	}

	fn touched_by(&self, task: TaskId, path: &str) -> Vec<Concern> {
		let changes = self.data.changes.get(&task);
		let file = changes.and_then(|it| it.files.iter().find(|file| file.path == path));
		file.map_or_else(Vec::new, |file| touched(file.clone()))
	}
}

fn touched(file: Arc<FileChange>) -> Vec<Concern> {
	Concern::of(&Changes { files: vec![file] })
}

#[cfg(test)]
mod tests;
