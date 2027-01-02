//! Adding a project of others: its steps with their times, and the only one that others can see, which
//! is not done without the yes of the person.

use std::{
	collections::HashMap,
	hash::{BuildHasher, RandomState},
	path::PathBuf,
	sync::{Arc, mpsc::Sender},
	time::{Duration, Instant, SystemTime},
};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Rules, Studied, Unfit, clone, find::unfit, stop::Stop};
use crate::{
	GitError, ProjectId, TaskId, Update,
	engine::PANICKED,
	engine::{Back, State},
	forge::{self, GitHub, Slug},
};

/// Something that only happens if the person says yes to it. Each is another, so an old yes is not one
/// for what came after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OfferId(pub(crate) u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OthersCommand {
	/// Bring a project to this computer.
	Add { project: Slug, fork: Fork },
}

/// The copy of a project in the account of the person, which is where what they send goes out from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fork {
	/// The person can write in it, so it is one of theirs and there is no need of a copy.
	Own,
	/// Not everybody can see it, and the person can only read it. Nothing is sent there.
	Private,
	/// Nothing is going to be sent.
	Not,
	/// The one that they have. None is made.
	Known,
	/// The one that they have or, without one, a new one in this account, where everybody sees it. Only
	/// the person says yes to it: what a model takes for a yes is not one, see
	/// [`is_yes`](super::is_yes).
	In(String),
}

/// A project of others on its way here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adding {
	pub project: Slug,
	pub fork: Fork,
	pub stage: Stage,
	pub took: Vec<Took>,
}

impl Adding {
	pub(crate) fn new(project: Slug, fork: Fork) -> Self {
		Self {
			project,
			fork,
			stage: Stage::Looking,
			took: Vec::new(),
		}
	}

	pub fn is_under_way(&self) -> bool {
		matches!(self.stage, Stage::Looking | Stage::Doing(_))
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
	Looking,
	Doing(AddStep),
	Added(ProjectId),
	Failed(AddTrouble),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddStep {
	/// The copy in the account of the person.
	Copy,
	/// Bringing it here, to where its code can do nothing.
	Bring,
	/// Reading how its people want the changes.
	Read,
}

/// A step that ended well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Took {
	pub step: AddStep,
	pub time: Duration,
	/// What did it, when it is one command.
	pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddTrouble {
	Forge(forge::Error),
	Git(GitError),
	Unfit(Unfit),
	/// The person has no copy of it, and did not say yes to one in the account that is signed in now.
	NoCopy,
	/// Astreo was closed before it ended.
	Cut,
	/// The person did not want to wait for it.
	Stopped,
}

/// What is kept of a project of others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theirs {
	pub project: Slug,
	pub default_branch: String,
	/// The copy in the account of the person, when there is one.
	pub copy: Option<Slug>,
	pub rules: Rules,
}

#[derive(Default)]
pub(crate) struct Others {
	of: HashMap<ProjectId, Theirs>,
	adding: Vec<(Adding, Stop)>,
	/// Who waits for one to end.
	waiting: Vec<(Slug, Sender<Adding>)>,
	offers: u64,
}

impl Others {
	/// Another even than those of before Astreo was closed: the yes of a device can come later.
	pub(crate) fn next_offer(&mut self) -> OfferId {
		self.offers += 1;
		OfferId(RandomState::new().hash_one(self.offers))
	}
}

/// What a thread needs to add one.
struct Job {
	project: Slug,
	folder: PathBuf,
	github: GitHub,
	back: Back,
	copy: Copy,
	stop: Stop,
}

enum Copy {
	Not,
	/// It is there already.
	Known(Slug),
	/// The person said yes to it.
	Make,
}

impl State {
	pub(crate) fn others_command(&mut self, command: OthersCommand) {
		match command {
			OthersCommand::Add { project, fork } => self.add_theirs(project, fork),
		}
	}

	/// Brings what is known of the projects of others.
	pub(crate) fn load_others(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let kept = store
			.db()
			.prepare("SELECT project, record FROM others")
			.and_then(|mut rows| {
				rows.query_map([], |row| {
					Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
				})?
				.collect::<Result<Vec<_>, _>>()
			});
		match kept {
			Ok(kept) => {
				for (id, record) in kept {
					match serde_json::from_str(&record) {
						Ok(theirs) => _ = self.others.of.insert(ProjectId(id), theirs),
						// Nothing of it can be sent without what was there, and it is told then too.
						Err(error) => {
							let detail = error.to_string();
							let damaged = crate::StoreError::Damaged { detail };
							self.tell(Update::Failed(damaged.into()));
						}
					}
				}
			}
			Err(error) => self.tell(Update::Failed(crate::StoreError::from(error).into())),
		}
	}

	/// What is known of a project of others. None for one of the person.
	pub(crate) fn theirs(&self, project: ProjectId) -> Option<&Theirs> {
		self.others.of.get(&project)
	}

	pub(crate) fn theirs_of(&self, task: TaskId) -> Option<&Theirs> {
		self.theirs(self.data.world.task(task)?.project)
	}

	pub(crate) fn keep_theirs(&mut self, project: ProjectId, theirs: Theirs) {
		let record = serde_json::to_string(&theirs).expect("plain data");
		if let Some(store) = &self.store
			&& let Err(error) = store.db().execute(
				"INSERT OR REPLACE INTO others (project, record)
				SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
				params![project.0, record],
			) {
			self.tell(Update::Failed(crate::StoreError::from(error).into()));
		}
		self.others.of.insert(project, theirs);
	}

	pub(crate) fn forget_theirs(&mut self, project: ProjectId) {
		self.others.of.remove(&project);
	}

	pub(crate) fn known_theirs(&self, slug: &Slug) -> Option<(ProjectId, &Theirs)> {
		let mut known = self.others.of.iter();
		let (id, theirs) = known.find(|(_, theirs)| theirs.project.is(slug))?;
		self.data.world.project(*id).map(|_| (*id, theirs))
	}

	fn adding(&mut self, slug: &Slug) -> Option<&mut Adding> {
		let mut adding = self.others.adding.iter_mut().map(|(adding, _)| adding);
		adding.find(|adding| adding.project.is(slug))
	}

	/// For somebody that has just come.
	pub(crate) fn tell_addings(&self) {
		for (adding, _) in &self.others.adding {
			self.tell(Update::Adding(Arc::new(adding.clone())));
		}
	}

	pub(crate) fn is_bringing(&mut self, slug: &Slug) -> bool {
		self.adding(slug)
			.is_some_and(|adding| adding.is_under_way())
	}

	/// The person does not want to wait for what is on its way. It says so when it is not any more.
	pub(crate) fn stop_adding(&self) {
		for (adding, stop) in &self.others.adding {
			if adding.is_under_way() {
				stop.now();
			}
		}
	}

	pub(super) fn not_added(&mut self, slug: &Slug, trouble: AddTrouble) {
		self.change_adding(slug, |adding| adding.stage = Stage::Failed(trouble));
	}

	pub(super) fn change_adding(&mut self, slug: &Slug, change: impl FnOnce(&mut Adding)) {
		let Some(adding) = self.adding(slug) else {
			return;
		};
		change(adding);
		let adding = adding.clone();
		self.show_adding(&adding);
		if !adding.is_under_way() {
			let waiting = &mut self.others.waiting;
			for (_, waits) in waiting.extract_if(.., |(wanted, _)| wanted.is(slug)) {
				waits.send(adding.clone()).ok();
			}
		}
		self.tell(Update::Adding(Arc::new(adding)));
	}

	/// Tells how a project that is being added ends, once it does.
	pub(crate) fn when_added(&mut self, slug: &Slug, tell: Sender<Adding>) {
		match self.adding(slug) {
			Some(adding) if !adding.is_under_way() => _ = tell.send(adding.clone()),
			Some(_) => self.others.waiting.push((slug.clone(), tell)),
			None => {}
		}
	}

	/// Brings a project. If it is on its way, it goes on as it was asked for.
	pub(crate) fn add_theirs(&mut self, project: Slug, fork: Fork) {
		if self.is_bringing(&project) {
			return;
		}
		self.others
			.adding
			.retain(|(adding, _)| !adding.project.is(&project));
		let adding = Adding::new(project.clone(), fork.clone());
		let stop = Stop::default();
		self.others.adding.push((adding, stop.clone()));
		if matches!(fork, Fork::Own | Fork::Private) {
			return self.bring_own(project, fork == Fork::Private, stop);
		}
		if let Some((id, theirs)) = self.known_theirs(&project)
			&& (fork == Fork::Not || theirs.copy.is_some())
		{
			return self.change_adding(&project, |adding| adding.stage = Stage::Added(id));
		}
		self.change_adding(&project, |_| {});
		let (github, slug) = (self.pulls.github.clone(), project.clone());
		let sends = fork != Fork::Not;
		let lost = project.clone();
		self.work_or(
			"look at a project",
			move || look(&github, &slug, sends),
			move |state, looked| match looked.and_then(|found| copy(fork, found)) {
				_ if stop.is_set() => state.not_added(&project, AddTrouble::Stopped),
				Ok(copy) => state.bring_theirs(&project, copy, stop),
				Err(trouble) => state.not_added(&project, trouble),
			},
			move |state| state.not_added(&lost, AddTrouble::Git(GitError::Failed(PANICKED.into()))),
		);
	}

	fn bring_theirs(&mut self, slug: &Slug, copy: Copy, stop: Stop) {
		let Some(data) = self.data_folder() else {
			return;
		};
		let first = match copy {
			Copy::Make => AddStep::Copy,
			_ => AddStep::Bring,
		};
		self.change_adding(slug, |adding| adding.stage = Stage::Doing(first));
		let job = Job {
			project: slug.clone(),
			folder: data.join(super::FOLDER),
			github: self.pulls.github.clone(),
			back: self.back(),
			copy,
			stop: stop.clone(),
		};
		let slug = slug.clone();
		let lost = slug.clone();
		self.work_or(
			"add a project",
			move || bring(job),
			move |state, done| match done {
				Ok((place, theirs)) => state.brought_theirs(&slug, place, theirs),
				Err(_) if stop.is_set() => state.not_added(&slug, AddTrouble::Stopped),
				Err(trouble) => state.not_added(&slug, trouble),
			},
			move |state| state.not_added(&lost, AddTrouble::Git(GitError::Failed(PANICKED.into()))),
		);
	}

	pub(super) fn brought_theirs(&mut self, slug: &Slug, place: PathBuf, theirs: Theirs) {
		let name = theirs.project.name.clone();
		let id = self.insert_theirs(place, name);
		// What is kept of it is at its side there.
		self.save();
		self.keep_theirs(id, theirs);
		self.change_adding(slug, |adding| adding.stage = Stage::Added(id));
	}
}

/// Who would send things to a project, and the copy that they already have of it.
type Account = (String, Option<Slug>);

/// What the copy has to be for what is wanted of a project, as its things are now.
pub(crate) fn needs(github: &GitHub, slug: &Slug, sends: bool) -> Result<Fork, AddTrouble> {
	Ok(match look(github, slug, sends) {
		Err(AddTrouble::Unfit(Unfit::Own)) => Fork::Own,
		Err(AddTrouble::Unfit(Unfit::Private)) => Fork::Private,
		Err(trouble) => return Err(trouble),
		Ok(None) => Fork::Not,
		Ok(Some((_, Some(_)))) => Fork::Known,
		Ok(Some((account, None))) => Fork::In(account),
	})
}

/// The copy that there is or, only if the person said yes to one in that account, a new one.
fn copy(wanted: Fork, found: Option<Account>) -> Result<Copy, AddTrouble> {
	match (wanted, found) {
		(Fork::Not, _) | (_, None) => Ok(Copy::Not),
		(_, Some((_, Some(copy)))) => Ok(Copy::Known(copy)),
		(Fork::In(account), Some((now, None))) if account.eq_ignore_ascii_case(&now) => {
			Ok(Copy::Make)
		}
		_ => Err(AddTrouble::NoCopy),
	}
}

fn look(github: &GitHub, slug: &Slug, sends: bool) -> Result<Option<Account>, AddTrouble> {
	let listing = github.listing(slug).map_err(AddTrouble::Forge)?;
	match unfit(&listing, SystemTime::now()) {
		None | Some(Unfit::Quiet) => {}
		// It can still be read.
		Some(Unfit::Archived | Unfit::Closed) if !sends => {}
		Some(unfit) => return Err(AddTrouble::Unfit(unfit)),
	}
	if !sends {
		return Ok(None);
	}
	let login = github.person().map_err(AddTrouble::Forge)?.login;
	let known = github.fork_of(&listing.slug, &login);
	Ok(Some((login, known.map_err(AddTrouble::Forge)?)))
}

fn bring(job: Job) -> Result<(PathBuf, Theirs), AddTrouble> {
	let mut since = Instant::now();
	let mut ends = |step, next: Option<AddStep>, command: Option<String>| {
		let took = Took {
			step,
			time: since.elapsed(),
			command,
		};
		since = Instant::now();
		let slug = job.project.clone();
		job.back.apply(move |state| {
			state.change_adding(&slug, |adding| {
				adding.took.push(took);
				if let Some(next) = next {
					adding.stage = Stage::Doing(next);
				}
			});
		});
	};
	let github = &job.github;
	let copy = match job.copy {
		Copy::Not => None,
		Copy::Known(copy) => Some(copy),
		Copy::Make => {
			let made = github.fork(&job.project).map_err(AddTrouble::Forge)?;
			let command = format!("gh api -X POST repos/{}/forks", job.project);
			ends(AddStep::Copy, Some(AddStep::Bring), Some(command));
			Some(made)
		}
	};
	let listing = github.listing(&job.project).map_err(AddTrouble::Forge)?;
	let place = clone::bring(&job.folder, &listing, &job.stop).map_err(AddTrouble::Git)?;
	if let Some(copy) = &copy {
		clone::add_fork(&place, copy).map_err(AddTrouble::Git)?;
	}
	ends(AddStep::Bring, Some(AddStep::Read), None);
	let Studied { listing, rules, .. } = github.study(&listing.slug).map_err(AddTrouble::Forge)?;
	ends(AddStep::Read, None, None);
	let theirs = Theirs {
		project: listing.slug,
		default_branch: listing.default_branch,
		copy,
		rules,
	};
	Ok((place, theirs))
}
