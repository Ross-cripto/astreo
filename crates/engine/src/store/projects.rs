//! Adding folders as projects, and the tasks a person makes in them.

use std::{
	fs, io,
	os::unix::fs::MetadataExt,
	path::{Path, PathBuf},
	sync::Arc,
	time::SystemTime,
};

use crate::{
	Agent, Look, Origin, Project, ProjectId, Task, TaskId, TaskState, Update, World, engine::State,
};

/// Why something asked about projects and tasks was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectFailure {
	/// There is nothing at that path.
	NotFound { path: PathBuf },
	/// It is a file or something else.
	NotAFolder { path: PathBuf },
	/// The system does not let Astreo look in there.
	Unreadable { path: PathBuf },
	/// A project and a task need a name.
	EmptyName,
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

	fn next_task(&mut self, world: &World) -> TaskId {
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

/// The folder as it will be kept: without links or `..`, so the same one is not added twice. When it
/// already is a project's, by whatever name, there is nothing to add.
fn new_folder(path: &Path, known: &[PathBuf]) -> Result<Option<(PathBuf, Folder)>, ProjectFailure> {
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
	let same = known.iter().any(|known| {
		fs::metadata(known)
			.is_ok_and(|other| (other.dev(), other.ino()) == (found.dev(), found.ino()))
	});
	let folder = look_at(&real);
	Ok((!same).then_some((real, folder)))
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
	pub(crate) fn add_project(&mut self, path: PathBuf) {
		let known: Vec<PathBuf> = self
			.data
			.world
			.projects
			.iter()
			.map(|project| project.path.clone())
			.collect();
		self.work(
			"add project",
			move || new_folder(&path, &known),
			|state, found| match found {
				Ok(Some((path, folder))) => state.insert_project(path, folder),
				Ok(None) => {}
				Err(failure) => state.tell(Update::Failed(failure.into())),
			},
		);
	}

	fn insert_project(&mut self, path: PathBuf, folder: Folder) {
		// The same folder may have been asked for twice before the first was looked at.
		if self
			.data
			.world
			.projects
			.iter()
			.any(|known| known.path == path)
		{
			return;
		}
		let name = path.file_name().map_or_else(
			|| path.to_string_lossy().into_owned(),
			|name| name.to_string_lossy().into_owned(),
		);
		let project = Project {
			id: self.ids.next_project(&self.data.world),
			name,
			look: next_look(&self.data.world),
			origin: Origin::Own,
			path,
			missing: folder.missing,
			git: folder.git,
			tasks: Vec::new(),
		};
		self.data.world.projects.push(Arc::new(project));
		self.tell_world();
	}

	/// Looks again at every project's folder, which may have been moved, deleted or put back.
	pub(crate) fn check_folders(&self) {
		let paths: Vec<(ProjectId, PathBuf)> = self
			.data
			.world
			.projects
			.iter()
			.map(|project| (project.id, project.path.clone()))
			.collect();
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

	fn project_mut(&mut self, id: ProjectId) -> Option<&mut Arc<Project>> {
		self.data
			.world
			.projects
			.iter_mut()
			.find(|project| project.id == id)
	}

	/// Forgets a project and all that Astreo knows about it. Its folder is not touched.
	pub(crate) fn remove_project(&mut self, id: ProjectId) {
		let Some(at) = self.data.world.projects.iter().position(|p| p.id == id) else {
			return;
		};
		let project = self.data.world.projects.remove(at);
		for task in &project.tasks {
			self.data.conversations.remove(&task.id);
			self.data.changes.remove(&task.id);
			self.data.reviews.remove(&task.id);
			self.forget_place(task.id);
		}
		self.forget_closed(id);
		self.forget_harness(id);
		self.tell_world();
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

	/// A task starts paused: nothing is running until an agent is started in it.
	pub(crate) fn new_task(&mut self, project: ProjectId, title: &str, agent: Agent) {
		let title = title.trim();
		if title.is_empty() {
			self.tell(Update::Failed(ProjectFailure::EmptyName.into()));
			return;
		}
		if self.data.world.project(project).is_none() {
			return;
		}
		let task = Arc::new(Task {
			id: self.ids.next_task(&self.data.world),
			project,
			title: title.into(),
			agent,
			state: TaskState::Paused,
			changed_at: SystemTime::now(),
			branch: None,
		});
		if let Some(project) = self.project_mut(project) {
			Arc::make_mut(project).tasks.push(task);
			self.tell_world();
		}
	}
}
