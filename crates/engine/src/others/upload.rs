//! A project of the person that goes up to their account of GitHub for the first time. Only their yes
//! to the account, the name and who will see it does it, and what goes is looked at before.

use std::{
	path::{Path, PathBuf},
	sync::mpsc::Sender,
	time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
	GitError, Origin, ProjectId, Repository, StoreError,
	engine::PANICKED,
	engine::{Back, State},
	forge::{self, GitHub, Slug, is_at},
	limits::{Harness, Place},
	pulls::with_secret,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
	pub project: ProjectId,
	pub to: Slug,
	/// Everybody can see it, because the person said so.
	pub public: bool,
	pub stage: UploadStage,
	/// The steps that ended well.
	pub took: Vec<(UploadStep, Duration)>,
}

impl Upload {
	pub(crate) fn new(project: ProjectId, to: Slug, public: bool) -> Self {
		Self {
			project,
			to,
			public,
			stage: UploadStage::Doing(UploadStep::Check),
			took: Vec::new(),
		}
	}

	/// From the beginning, but for the repository if it was made.
	pub(crate) fn again(self) -> Self {
		let is_made = |(step, _): &(UploadStep, Duration)| *step == UploadStep::Make;
		Self {
			took: self.took.into_iter().filter(is_made).collect(),
			..Self::new(self.project, self.to, self.public)
		}
	}

	pub fn is_under_way(&self) -> bool {
		matches!(self.stage, UploadStage::Doing(_))
	}

	/// The repository that is there is the one that this made.
	fn is_made(&self) -> bool {
		self.took.iter().any(|(step, _)| *step == UploadStep::Make)
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadStage {
	Doing(UploadStep),
	Done,
	Failed(UploadTrouble),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadStep {
	/// Looking for what must not leave.
	Check,
	/// The empty repository in the account.
	Make,
	Send,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadTrouble {
	Forge(forge::Error),
	Git(GitError),
	/// The account has another one with that name.
	Taken,
	/// It goes somewhere already, and that is not changed.
	HasRemote,
	/// It is a folder of a repository that has more than it.
	Part,
	/// What looks like a password or a key would leave in this file.
	Secret {
		file: String,
	},
	/// The person said yes to another account than the one that is signed in now.
	OtherAccount,
	/// What is there is not as the person said, as when its owner lets nothing be private.
	NotAsSaid,
	/// Astreo was closed before it ended.
	Cut,
}

impl From<GitError> for UploadTrouble {
	fn from(error: GitError) -> Self {
		Self::Git(error)
	}
}

impl From<forge::Error> for UploadTrouble {
	fn from(error: forge::Error) -> Self {
		Self::Forge(error)
	}
}

#[derive(Default)]
pub(crate) struct Uploads {
	now: Vec<Upload>,
	/// Who waits for one to end.
	waiting: Vec<(ProjectId, Sender<Upload>)>,
}

/// What a thread needs to send one.
struct Job {
	upload: Upload,
	path: PathBuf,
	copies: PathBuf,
	github: GitHub,
	harness: Result<Harness, StoreError>,
	back: Back,
}

/// What can be known before the person is asked.
pub(crate) fn can_go(path: &Path, copies: &Path) -> Result<(), UploadTrouble> {
	let repository = Repository::open(path, copies)?;
	if repository.is_part() {
		return Err(UploadTrouble::Part);
	}
	if !repository.remotes()?.is_empty() {
		return Err(UploadTrouble::HasRemote);
	}
	Ok(())
}

impl State {
	/// Sends what the person said yes to.
	pub(crate) fn upload(&mut self, upload: Upload) {
		let project = upload.project;
		self.uploads.now.retain(|known| known.project != project);
		self.uploads.now.push(upload.clone());
		self.change_upload(project, |_| {});
		let own = self.data.world.project(project);
		let own = own.filter(|known| known.origin == Origin::Own);
		let (Some(known), Some(data)) = (own, self.data_folder()) else {
			return self.change_upload(project, |upload| {
				upload.stage = UploadStage::Failed(UploadTrouble::Git(GitError::Gone));
			});
		};
		let job = Job {
			upload,
			path: known.path.clone(),
			copies: data.join("copies"),
			github: self.pulls.github.clone(),
			harness: self.harness(project),
			back: self.back(),
		};
		self.work_or(
			"upload a project",
			move || send(&job),
			move |state, sent| {
				state.change_upload(project, |upload| {
					upload.stage = match sent {
						Ok(()) => UploadStage::Done,
						Err(trouble) => UploadStage::Failed(trouble),
					};
				});
			},
			move |state| {
				state.change_upload(project, |upload| {
					upload.stage =
						UploadStage::Failed(UploadTrouble::Git(GitError::Failed(PANICKED.into())));
				});
			},
		);
	}

	pub(crate) fn is_uploading(&self, project: ProjectId) -> bool {
		let mut now = self.uploads.now.iter();
		now.any(|upload| upload.project == project && upload.is_under_way())
	}

	/// Tells how one that is under way ends, once it does.
	pub(crate) fn when_uploaded(&mut self, project: ProjectId, tell: Sender<Upload>) {
		let known = self.uploads.now.iter().find(|it| it.project == project);
		match known {
			Some(upload) if !upload.is_under_way() => _ = tell.send(upload.clone()),
			Some(_) => self.uploads.waiting.push((project, tell)),
			None => {}
		}
	}

	fn change_upload(&mut self, project: ProjectId, change: impl FnOnce(&mut Upload)) {
		let mut now = self.uploads.now.iter_mut();
		let Some(upload) = now.find(|upload| upload.project == project) else {
			return;
		};
		change(upload);
		let upload = upload.clone();
		self.show_upload(&upload);
		if !upload.is_under_way() {
			let waiting = &mut self.uploads.waiting;
			for (_, waits) in waiting.extract_if(.., |(wanted, _)| *wanted == project) {
				waits.send(upload.clone()).ok();
			}
		}
	}
}

impl Job {
	fn ended(&self, step: UploadStep, since: Instant, next: Option<UploadStep>) {
		let (project, time) = (self.upload.project, since.elapsed());
		self.back.apply(move |state| {
			state.change_upload(project, |upload| {
				upload.took.retain(|(known, _)| *known != step);
				upload.took.push((step, time));
				upload.took.sort_by_key(|(step, _)| *step);
				if let Some(next) = next {
					upload.stage = UploadStage::Doing(next);
				}
			});
		});
	}
}

fn send(job: &Job) -> Result<(), UploadTrouble> {
	let (github, to, public) = (&job.github, &job.upload.to, job.upload.public);
	let is_made = job.upload.is_made();
	let since = Instant::now();
	let repository = Repository::open(&job.path, &job.copies)?;
	if repository.is_part() {
		return Err(UploadTrouble::Part);
	}
	// It can have been written by this, when what came after failed.
	let is_ours = |remotes: &[String]| is_made && remotes == ["origin"] && is_at(&job.path, to);
	let remotes = repository.remotes()?;
	if !remotes.is_empty() && !is_ours(&remotes) {
		return Err(UploadTrouble::HasRemote);
	}
	if !(github.person()?.login).eq_ignore_ascii_case(&to.owner) {
		return Err(UploadTrouble::OtherAccount);
	}
	let first = repository.first()?;
	let place = Place {
		project: job.upload.project,
		copy: job.path.clone(),
		folder: job.path.clone(),
		home: PathBuf::new(),
		writable: Vec::new(),
		branch: Some(first.branch.clone()),
		protected: Vec::new(),
	};
	if let Some(file) = with_secret(&job.harness, &place, &first.adds) {
		return Err(UploadTrouble::Secret { file: file.into() });
	}
	let there = match github.listing(to) {
		Ok(there) if is_made => Some(there),
		Ok(_) => return Err(UploadTrouble::Taken),
		// It is not there, or not for this account.
		Err(forge::Error::NoPermission) => None,
		Err(error) => return Err(error.into()),
	};
	let next = match there {
		Some(_) => UploadStep::Send,
		None => UploadStep::Make,
	};
	job.ended(UploadStep::Check, since, Some(next));

	let there = match there {
		Some(there) => there,
		None => {
			let since = Instant::now();
			let made = github.create(&to.name, public)?;
			let made = made.ok_or(UploadTrouble::Taken)?;
			job.ended(UploadStep::Make, since, Some(UploadStep::Send));
			made
		}
	};
	if there.public != public || !there.slug.is(to) {
		return Err(UploadTrouble::NotAsSaid);
	}
	let since = Instant::now();
	github.push_first(&job.path, to, &first.commit, &first.branch)?;
	repository.keep_origin(&github.address_to_keep(to), &first)?;
	job.ended(UploadStep::Send, since, None);
	Ok(())
}
