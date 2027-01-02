//! The folders a person works in, as projects.

use std::{
	fs, io,
	os::unix::fs::MetadataExt,
	path::{Path, PathBuf},
	sync::Arc,
	thread,
	time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{Look, Origin, Project, ProjectId, TaskId, Update, World, engine::State};

/// For how long a project that was removed can come back.
const UNDO: Duration = Duration::from_secs(8);

/// Why something asked about projects and tasks was not done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectFailure {
	/// There is nothing at that path.
	NotFound { path: PathBuf },
	/// It is a file or something else.
	NotAFolder { path: PathBuf },
	/// The system does not let Astreo look in there.
	Unreadable { path: PathBuf },
	/// A project and a task need a name.
	EmptyName,
	/// It is the folder of another project.
	Taken { path: PathBuf },
}

/// The last ids given, so none is given twice.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ids {
	pub(super) project: i64,
	pub(super) task: i64,
}

impl Ids {
	fn next_project(&mut self, world: &World) -> ProjectId {
		let used = world.projects.iter().map(|project| project.id.0).max();
		self.project = self.project.max(used.unwrap_or(0)) + 1;
		ProjectId(self.project)
	}

	pub(crate) fn next_task(&mut self, world: &World) -> TaskId {
		let used = world.tasks().map(|task| task.id.0).max();
		self.task = self.task.max(used.unwrap_or(0)) + 1;
		TaskId(self.task)
	}
}

/// What there is at a project's path.
#[derive(Clone, Copy)]
struct Folder {
	missing: bool,
	git: bool,
}

fn look_at(path: &Path) -> Folder {
	let missing = match fs::metadata(path) {
		Ok(found) => !found.is_dir(),
		// A folder Astreo may not look into is still there.
		Err(error) => error.kind() != io::ErrorKind::PermissionDenied,
	};
	Folder {
		missing,
		// A folder in a work tree, and a file in a linked one or a submodule.
		git: !missing && path.join(".git").exists(),
	}
}

/// What a folder the person brings turns out to be.
enum Brought {
	/// As it will be kept: without links or `..`, so the same one is not added twice.
	New(PathBuf, Folder),
	/// It already is a project's, by whatever name.
	Known(ProjectId),
}

fn bring(path: &Path, known: &[(ProjectId, PathBuf)]) -> Result<Brought, ProjectFailure> {
	let failure = |error: io::Error| {
		let path = path.to_path_buf();
		match error.kind() {
			io::ErrorKind::NotFound => ProjectFailure::NotFound { path },
			io::ErrorKind::NotADirectory => ProjectFailure::NotAFolder { path },
			_ => ProjectFailure::Unreadable { path },
		}
	};
	let real = fs::canonicalize(path).map_err(failure)?;
	let found = fs::metadata(&real).map_err(failure)?;
	if !found.is_dir() {
		return Err(ProjectFailure::NotAFolder {
			path: path.to_path_buf(),
		});
	}
	fs::read_dir(&real).map_err(failure)?;
	// A disk that ignores capitals gives two spellings of one folder, which only this tells apart.
	let same = known.iter().find(|(_, known)| {
		fs::metadata(known)
			.is_ok_and(|other| (other.dev(), other.ino()) == (found.dev(), found.ino()))
	});
	Ok(match same {
		Some((project, _)) => Brought::Known(*project),
		None => {
			let folder = look_at(&real);
			Brought::New(real, folder)
		}
	})
}

/// The first look no project has, or the one fewest have.
fn next_look(world: &World) -> Look {
	Look::ALL
		.into_iter()
		.min_by_key(|look| {
			world
				.projects
				.iter()
				.filter(|project| project.look == *look)
				.count()
		})
		.expect("there are looks")
}

impl State {
	/// Makes a folder a project, and tells which one it is now, also when it already was.
	pub(crate) fn add_projects(&mut self, paths: Vec<PathBuf>) {
		let known = self.folders();
		self.work(
			"add projects",
			move || {
				paths
					.iter()
					.map(|path| bring(path, &known))
					.collect::<Vec<_>>()
			},
			|state, found| {
				for found in found {
					match found {
						Ok(Brought::New(path, folder)) => state.insert_project(path, folder),
						Ok(Brought::Known(project)) => state.tell(Update::Added(project)),
						Err(failure) => state.tell(Update::Failed(failure.into())),
					}
				}
			},
		);
	}

	/// Makes a folder a project without taking the person to it. `answer` runs in the engine's
	/// thread with the one it is now.
	pub(crate) fn add_project_apart(
		&self,
		path: PathBuf,
		answer: impl FnOnce(&mut State, Result<ProjectId, ProjectFailure>) + Send + 'static,
	) {
		let known = self.folders();
		self.work(
			"add project",
			move || bring(&path, &known),
			|state, found| {
				let project = found.map(|found| match found {
					Brought::New(path, folder) => state.put_project(path, folder),
					Brought::Known(project) => project,
				});
				answer(state, project);
			},
		);
	}

	pub(crate) fn folders(&self) -> Vec<(ProjectId, PathBuf)> {
		self.data
			.world
			.projects
			.iter()
			.map(|project| (project.id, project.path.clone()))
			.collect()
	}

	fn insert_project(&mut self, path: PathBuf, folder: Folder) {
		let project = self.put_project(path, folder);
		self.tell(Update::Added(project));
	}

	fn put_project(&mut self, path: PathBuf, folder: Folder) -> ProjectId {
		let name = path.file_name().map_or_else(
			|| path.to_string_lossy().into_owned(),
			|name| name.to_string_lossy().into_owned(),
		);
		self.insert(path, folder, name, Origin::Own)
	}

	/// The same for one of others, which was brought to `path` and has the name they gave it. Who asked
	/// for it hears of it with its steps, in [`Update::Adding`].
	pub(crate) fn insert_theirs(&mut self, path: PathBuf, name: String) -> ProjectId {
		let folder = Folder {
			missing: false,
			git: true,
		};
		self.insert(path, folder, name, Origin::Others)
	}

	fn insert(&mut self, path: PathBuf, folder: Folder, name: String, origin: Origin) -> ProjectId {
		// The same folder may have been asked for twice before the first was looked at.
		if let Some(known) = self.data.world.projects.iter().find(|p| p.path == path) {
			return known.id;
		}
		// The person changed their mind.
		if let Some(id) = self.removed_in(&path) {
			self.undo_remove(id);
			return id;
		}
		let id = self.ids.next_project(&self.data.world);
		let project = Project {
			id,
			name,
			look: next_look(&self.data.world),
			origin,
			path,
			missing: folder.missing,
			git: folder.git,
			tasks: Vec::new(),
		};
		self.data.world.projects.push(Arc::new(project));
		self.tell_world();
		self.count_visits();
		id
	}

	/// The folder of a project was moved, and the person says where it is now.
	pub(crate) fn point_project(&mut self, id: ProjectId, path: PathBuf) {
		let known = self.folders();
		self.work(
			"point project",
			move || (bring(&path, &known), path),
			move |state, (found, path)| match found {
				Ok(Brought::New(path, folder)) => {
					// Another one may have been put there while it was looked at.
					let mut others = state.data.world.projects.iter();
					if others.any(|other| other.id != id && other.path == path) {
						return state.tell(Update::Failed(ProjectFailure::Taken { path }.into()));
					}
					// A folder is of one project, also while one can come back.
					if state.removed_in(&path).is_some() {
						state.forget_removed();
					}
					if let Some(project) = state.project_mut(id) {
						let project = Arc::make_mut(project);
						project.path = path;
						project.missing = folder.missing;
						project.git = folder.git;
						state.tell_world();
					}
				}
				// It was put back where it was.
				Ok(Brought::Known(other)) if other == id => state.check_folders(),
				Ok(Brought::Known(_)) => {
					state.tell(Update::Failed(ProjectFailure::Taken { path }.into()));
				}
				Err(failure) => state.tell(Update::Failed(failure.into())),
			},
		);
	}

	/// Looks again at every project's folder, which may have been moved, deleted or put back.
	pub(crate) fn check_folders(&self) {
		// The projects of the drawings have none.
		if self.store.is_none() {
			return;
		}
		let paths = self.folders();
		self.work(
			"check folders",
			move || {
				paths
					.into_iter()
					.map(|(id, path)| (id, look_at(&path)))
					.collect::<Vec<_>>()
			},
			|state, found| {
				let mut changed = false;
				for (id, folder) in found {
					if let Some(project) = state.project_mut(id)
						&& (project.missing, project.git) != (folder.missing, folder.git)
					{
						let project = Arc::make_mut(project);
						project.missing = folder.missing;
						project.git = folder.git;
						changed = true;
					}
				}
				if changed {
					state.tell_world();
				}
			},
		);
	}

	pub(crate) fn project_mut(&mut self, id: ProjectId) -> Option<&mut Arc<Project>> {
		self.data
			.world
			.projects
			.iter_mut()
			.find(|project| project.id == id)
	}

	/// The project that can still come back, if this is its folder.
	fn removed_in(&self, path: &Path) -> Option<ProjectId> {
		let removed = self.data.world.removed.as_ref();
		Some(removed.filter(|project| project.path == path)?.id)
	}

	/// Takes a project out at once, with a while to bring it back. Nothing of it runs meanwhile, and
	/// its folder is not touched.
	pub(crate) fn remove_project(&mut self, id: ProjectId) {
		let Some(project) = self.data.world.project(id).cloned() else {
			return;
		};
		self.forget_removed();
		self.leave_project_terminals(id);
		self.stop_of_harness(id);
		for task in &project.tasks {
			self.leave_web(task.id);
			self.leave_place(task.id);
			self.leave_pull(task.id);
		}
		let world = &mut self.data.world;
		let Some(at) = world.projects.iter().position(|p| p.id == id) else {
			return;
		};
		world.removed = Some(world.projects.remove(at));
		self.removed = Some((at, Instant::now()));
		self.tell_world();
		self.work(
			"remove project",
			|| thread::sleep(UNDO),
			|state, ()| {
				// It may have come back and been removed again meanwhile.
				if state.removed.is_some_and(|(_, at)| at.elapsed() >= UNDO) {
					state.forget_removed();
				}
			},
		);
	}

	pub(crate) fn undo_remove(&mut self, id: ProjectId) {
		let world = &mut self.data.world;
		let Some(project) = world.removed.take_if(|project| project.id == id) else {
			return;
		};
		let at = self.removed.take().map_or(0, |(at, _)| at);
		world
			.projects
			.insert(at.min(world.projects.len()), project.clone());
		self.tell_world();
		self.refresh_page();
		for task in &project.tasks {
			self.follow_pull(task.id);
		}
	}

	pub(crate) fn forget_removed(&mut self) {
		self.removed = None;
		if let Some(project) = self.data.world.removed.take() {
			self.forget_all_of(&project);
			self.tell_world();
		}
	}

	/// Forgets all that was said and done in a project that is not there any more.
	pub(crate) fn forget_all_of(&mut self, project: &Project) {
		let id = project.id;
		let closed = self.take_closed(id);
		for task in project.tasks.iter().map(|task| task.id).chain(closed) {
			self.data.conversations.remove(&task);
			self.data.changes.remove(&task);
			self.data.reviews.remove(&task);
			self.forget_web(task);
			self.forget_place(task);
		}
		self.forget_project(id);
		self.forget_harness(id);
		self.forget_keys(id);
		self.forget_theirs(id);
	}

	pub(crate) fn rename_project(&mut self, id: ProjectId, name: &str) {
		let name = name.trim();
		if name.is_empty() {
			self.tell(Update::Failed(ProjectFailure::EmptyName.into()));
		} else if let Some(project) = self.project_mut(id) {
			Arc::make_mut(project).name = name.into();
			self.tell_world();
		}
	}

	pub(crate) fn move_project(&mut self, id: ProjectId, to: usize) {
		let projects = &mut self.data.world.projects;
		if let Some(from) = projects.iter().position(|project| project.id == id) {
			let project = projects.remove(from);
			projects.insert(to.min(projects.len()), project);
			self.tell_world();
		}
	}
}
