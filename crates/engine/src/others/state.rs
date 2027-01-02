//! Adding a project of others: its steps with their times, and the yes of the person for the only one
//! that others can see.

use std::{
	collections::HashMap,
	hash::{BuildHasher, RandomState},
	path::PathBuf,
	sync::Arc,
	time::{Duration, Instant, SystemTime},
};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Rules, Studied, Unfit, clone, find::unfit};
use crate::{
	GitError, ProjectId, TaskId, Update,
	engine::{Back, State},
	forge::{self, GitHub, Slug},
};

/// Something that only happens if the person says yes to it. Each is another, so an old yes is not one
/// for what came after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OfferId(pub(crate) u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OthersCommand {
	/// Bring a project to this computer. With `copy`, and if the account of the person has none, it
	/// first asks whether to make one there.
	Add { project: Slug, copy: bool },
	/// What the person says to [`Stage::Asks`]. Only they can: what a model takes for a yes is not one,
	/// see [`is_yes`](super::is_yes).
	Answer { offer: OfferId, yes: bool },
}

/// A project of others on its way here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adding {
	pub project: Slug,
	/// The account where its copy is or would be.
	pub account: Option<String>,
	pub stage: Stage,
	pub took: Vec<Took>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Stage {
	Looking,
	/// Whether to make a copy of the project in `account`, where everybody sees it. Nothing else is
	/// done until the person says.
	Asks(OfferId),
	Doing(AddStep),
	Added(ProjectId),
	/// The person said no.
	Left,
	Failed(AddTrouble),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
pub enum AddTrouble {
	Forge(forge::Error),
	Git(GitError),
	Unfit(Unfit),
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
	adding: Vec<Adding>,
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
			OthersCommand::Add { project, copy } => self.add_theirs(project, copy),
			OthersCommand::Answer { offer, yes } => self.answer_add(offer, yes),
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
				let read = |(id, record): (i64, String)| {
					Some((ProjectId(id), serde_json::from_str(&record).ok()?))
				};
				self.others.of = kept.into_iter().filter_map(read).collect();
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

	fn known_theirs(&self, slug: &Slug) -> Option<(ProjectId, &Theirs)> {
		let mut known = self.others.of.iter();
		let (id, theirs) = known.find(|(_, theirs)| theirs.project.is(slug))?;
		self.data.world.project(*id).map(|_| (*id, theirs))
	}

	fn adding(&mut self, slug: &Slug) -> Option<&mut Adding> {
		let mut adding = self.others.adding.iter_mut();
		adding.find(|adding| adding.project.is(slug))
	}

	/// For somebody that has just come.
	pub(crate) fn tell_addings(&self) {
		for adding in &self.others.adding {
			self.tell(Update::Adding(Arc::new(adding.clone())));
		}
	}

	fn change_adding(&mut self, slug: &Slug, change: impl FnOnce(&mut Adding)) {
		if let Some(adding) = self.adding(slug) {
			change(adding);
			let adding = Arc::new(adding.clone());
			self.tell(Update::Adding(adding));
		}
	}

	fn add_theirs(&mut self, project: Slug, copy: bool) {
		let busy = |adding: &&mut Adding| matches!(adding.stage, Stage::Looking | Stage::Doing(_));
		if self.adding(&project).filter(busy).is_some() {
			return;
		}
		self.others
			.adding
			.retain(|adding| !adding.project.is(&project));
		self.others.adding.push(Adding {
			project: project.clone(),
			account: None,
			stage: Stage::Looking,
			took: Vec::new(),
		});
		if let Some((id, theirs)) = self.known_theirs(&project)
			&& (!copy || theirs.copy.is_some())
		{
			self.change_adding(&project, |adding| adding.stage = Stage::Added(id));
			return self.tell(Update::Added(id));
		}
		self.change_adding(&project, |_| {});
		let (github, slug) = (self.pulls.github.clone(), project.clone());
		self.work(
			"look at a project",
			move || look(&github, &slug, copy),
			move |state, looked| state.looked_at_theirs(&project, copy, looked),
		);
	}

	fn looked_at_theirs(
		&mut self,
		slug: &Slug,
		copy: bool,
		looked: Result<Option<(String, Option<Slug>)>, AddTrouble>,
	) {
		match looked {
			Err(trouble) => self.change_adding(slug, |it| it.stage = Stage::Failed(trouble)),
			Ok(Some((account, None))) if copy => {
				let offer = self.others.next_offer();
				self.change_adding(slug, |adding| {
					adding.account = Some(account);
					adding.stage = Stage::Asks(offer);
				});
			}
			Ok(found) => {
				let (account, known) = found.unzip();
				self.change_adding(slug, |adding| adding.account = account);
				self.bring_theirs(slug, known.flatten().map_or(Copy::Not, Copy::Known));
			}
		}
	}

	fn answer_add(&mut self, offer: OfferId, yes: bool) {
		let mut adding = self.others.adding.iter();
		let Some(slug) = adding
			.find(|adding| adding.stage == Stage::Asks(offer))
			.map(|adding| adding.project.clone())
		else {
			return;
		};
		if yes {
			self.bring_theirs(&slug, Copy::Make);
		} else {
			self.change_adding(&slug, |adding| adding.stage = Stage::Left);
		}
	}

	fn bring_theirs(&mut self, slug: &Slug, copy: Copy) {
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
		};
		let slug = slug.clone();
		self.work(
			"add a project",
			move || bring(job),
			move |state, done| match done {
				Ok((place, theirs)) => state.brought_theirs(&slug, place, theirs),
				Err(trouble) => {
					state.change_adding(&slug, |adding| adding.stage = Stage::Failed(trouble));
				}
			},
		);
	}

	fn brought_theirs(&mut self, slug: &Slug, place: PathBuf, theirs: Theirs) {
		let name = theirs.project.name.clone();
		let id = self.insert_theirs(place, name);
		// What is kept of it is at its side there.
		self.save();
		self.keep_theirs(id, theirs);
		self.change_adding(slug, |adding| adding.stage = Stage::Added(id));
	}
}

/// Who would send things to a project and the copy that they already have of it, if one is wanted.
fn look(
	github: &GitHub,
	slug: &Slug,
	copy: bool,
) -> Result<Option<(String, Option<Slug>)>, AddTrouble> {
	let listing = github.listing(slug).map_err(AddTrouble::Forge)?;
	match unfit(&listing, SystemTime::now()) {
		None | Some(Unfit::Quiet) => {}
		// It can still be read.
		Some(Unfit::Archived | Unfit::Closed) if !copy => {}
		Some(unfit) => return Err(AddTrouble::Unfit(unfit)),
	}
	if !copy {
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
	let place = clone::bring(&job.folder, &listing).map_err(AddTrouble::Git)?;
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
