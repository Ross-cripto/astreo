//! A project of the person that is on GitHub, or a private one that they can only read, brought to where
//! the new ones begin. It is made by hand, as those of others, so nothing that it brings can run.

use std::{
	fs, io,
	path::{Path, PathBuf},
	time::Instant,
};

use super::{
	AddStep, AddTrouble, Rules, Stage, Theirs, Took,
	clone::{BRING, SETTINGS, SPREAD, fits},
	stop::Stop,
};
use crate::{
	GitError, ProjectId,
	engine::PANICKED,
	engine::State,
	forge::{self, GitHub, Listing, Slug, is_at},
	git::{
		self,
		run::{Git, STRANGERS},
	},
};

/// The name of a folder is looked for this many times.
const NAMES: usize = 50;

enum Brought {
	/// It was here, and it is this one.
	Known(ProjectId),
	New(PathBuf, Listing),
}

/// The project that is that repository.
pub(crate) fn among(folders: &[(ProjectId, PathBuf)], slug: &Slug) -> Option<ProjectId> {
	let mut folders = folders.iter();
	folders
		.find(|(_, folder)| is_at(folder, slug))
		.map(|(id, _)| *id)
}

impl State {
	/// Brings a project of the person. In a box it is private, and they can only read it.
	pub(super) fn bring_own(&mut self, slug: Slug, boxed: bool, stop: Stop) {
		if let Some((id, _)) = self.known_theirs(&slug) {
			return self.change_adding(&slug, |adding| adding.stage = Stage::Added(id));
		}
		self.change_adding(&slug, |_| {});
		let Some(projects) = self.bots.projects() else {
			return self.not_added(&slug, AddTrouble::Git(GitError::Gone));
		};
		let folders = self.folders();
		let (github, back, wanted) = (self.pulls.github.clone(), self.back(), slug.clone());
		let stopped = stop.clone();
		let lost = slug.clone();
		self.work_or(
			"bring a project of the person",
			move || {
				let listing = github.listing(&wanted).map_err(AddTrouble::Forge)?;
				if !boxed && !listing.can_push {
					return Err(AddTrouble::Forge(forge::Error::NoPermission));
				}
				if let Some(id) = among(&folders, &listing.slug) {
					return Ok(Brought::Known(id));
				}
				let asked = wanted.clone();
				back.apply(move |state| {
					state.change_adding(&asked, |adding| {
						adding.stage = Stage::Doing(AddStep::Bring);
					});
				});
				let since = Instant::now();
				let new = New {
					github: &github,
					listing: &listing,
					boxed,
					stop: &stop,
				};
				let place = new.bring(&projects)?;
				let took = Took {
					step: AddStep::Bring,
					time: since.elapsed(),
					command: None,
				};
				back.apply(move |state| {
					state.change_adding(&wanted, |adding| adding.took.push(took));
				});
				Ok(Brought::New(place, listing))
			},
			move |state, brought| match brought {
				Ok(Brought::Known(id)) => {
					state.change_adding(&slug, |adding| adding.stage = Stage::Added(id));
				}
				Ok(Brought::New(place, listing)) => state.brought_own(slug, place, listing, boxed),
				Err(_) if stopped.is_set() => state.not_added(&slug, AddTrouble::Stopped),
				Err(trouble) => state.not_added(&slug, trouble),
			},
			move |state| state.not_added(&lost, AddTrouble::Git(GitError::Failed(PANICKED.into()))),
		);
	}

	fn brought_own(&mut self, slug: Slug, place: PathBuf, listing: Listing, boxed: bool) {
		if boxed {
			let theirs = Theirs {
				project: listing.slug,
				default_branch: listing.default_branch,
				copy: None,
				rules: Rules::default(),
			};
			return self.brought_theirs(&slug, place, theirs);
		}
		self.add_project_apart(place, move |state, project| match project {
			Ok(id) => state.change_adding(&slug, |adding| adding.stage = Stage::Added(id)),
			Err(_) => state.not_added(&slug, AddTrouble::Git(GitError::Gone)),
		});
	}
}

struct New<'a> {
	github: &'a GitHub,
	listing: &'a Listing,
	boxed: bool,
	stop: &'a Stop,
}

impl New<'_> {
	/// It is there whole or not at all, and what was there before is never touched.
	fn bring(&self, projects: &Path) -> Result<PathBuf, AddTrouble> {
		let failed = |error: io::Error| AddTrouble::Git(GitError::Failed(error.to_string()));
		fs::create_dir_all(projects).map_err(failed)?;
		let projects = projects.canonicalize().map_err(failed)?;
		let (place, is_there) = self.place(&projects).map_err(failed)?;
		if is_there {
			return Ok(place);
		}
		let halves = projects.join(".half");
		let half = halves.join(place.file_name().unwrap_or_default());
		_ = fs::remove_dir_all(&half);
		let made = self.begin(&half).and_then(|()| {
			if self.stop.is_set() {
				return Err(AddTrouble::Stopped);
			}
			fs::rename(&half, &place).map_err(failed)
		});
		_ = fs::remove_dir_all(&half);
		// Another one can be on its way in there.
		_ = fs::remove_dir(&halves);
		made.map(|()| place)
	}

	/// Where it goes, and whether it is there from another time.
	fn place(&self, projects: &Path) -> io::Result<(PathBuf, bool)> {
		let Slug { owner, name } = &self.listing.slug;
		let long = format!("{owner}-{name}");
		let short = (!name.starts_with('.')).then(|| name.clone());
		let more = (2..NAMES).map(|number| format!("{long}-{number}"));
		for name in short.into_iter().chain([long.clone()]).chain(more) {
			let place = projects.join(name);
			match place.symlink_metadata() {
				Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((place, false)),
				Err(error) => return Err(error),
				Ok(_) if self.is_it(&place) => return Ok((place, true)),
				Ok(_) => {}
			}
		}
		Err(io::ErrorKind::AlreadyExists.into())
	}

	fn is_it(&self, place: &Path) -> bool {
		let (key, value) = STRANGERS;
		let marked = Git::reading(place).ask(["config", "--local", "--get", key]);
		let boxed = marked.ok().flatten().is_some_and(|said| said == value);
		boxed == self.boxed && is_at(place, &self.listing.slug)
	}

	fn begin(&self, half: &Path) -> Result<(), AddTrouble> {
		let Listing {
			slug,
			default_branch: branch,
			..
		} = self.listing;
		let (url, settings) = self.github.address(slug).map_err(AddTrouble::Forge)?;
		let keep = self.github.address_to_keep(slug);
		self.write(half, branch, &url, settings, &keep)
			.map_err(AddTrouble::Git)
	}

	fn write(
		&self,
		half: &Path,
		branch: &str,
		url: &str,
		settings: Vec<String>,
		keep: &str,
	) -> Result<(), GitError> {
		fs::create_dir_all(half).map_err(|error| GitError::Failed(error.to_string()))?;
		let git = Git::new(half);
		let ours = format!("refs/heads/{branch}");
		if branch.starts_with('-') || git.ask(["check-ref-format", &ours])?.is_none() {
			return Err(GitError::Failed(format!("{branch:?} is not a branch")));
		}
		let first = format!("--initial-branch={branch}");
		git.run(["init", "--quiet", "--template=", &first])?;
		let mut kept = vec![
			("remote.origin.url".to_owned(), keep),
			(
				"remote.origin.fetch".into(),
				"+refs/heads/*:refs/remotes/origin/*",
			),
			(format!("branch.{branch}.remote"), "origin"),
			(format!("branch.{branch}.merge"), &ours),
		];
		if self.boxed {
			kept.extend(SETTINGS.iter().map(|(key, value)| ((*key).into(), *value)));
		}
		for (key, value) in kept {
			git.run(["config", &key, value])?;
		}
		let checks = SETTINGS.iter().filter(|(key, _)| key.starts_with("fetch."));
		let checks = checks.map(|(key, value)| format!("{key}={value}"));
		let settings: Vec<String> = settings.into_iter().chain(checks).collect();
		let mut fetch: Vec<&str> = settings.iter().flat_map(|it| ["-c", it]).collect();
		fetch.extend(["fetch", "--quiet", "--no-recurse-submodules"]);
		fetch.extend([
			"--end-of-options",
			url,
			"+refs/heads/*:refs/remotes/origin/*",
		]);
		self.stop
			.wait(Git::going_out(half).command(fetch)?, BRING)?;
		let theirs = format!("refs/remotes/origin/{branch}");
		let last = format!("{theirs}^{{commit}}");
		let Some(commit) = git.ask(["rev-parse", "--verify", "--quiet", &last])? else {
			// Nobody has sent anything there yet.
			return git::begin(half);
		};
		fits(&git, &commit)?;
		git.run(["symbolic-ref", "refs/remotes/origin/HEAD", &theirs])?;
		git.run(["update-ref", &ours, &commit])?;
		self.stop
			.wait(git.command(["reset", "--quiet", "--hard"])?, SPREAD)
	}
}
