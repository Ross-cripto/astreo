//! What the web of a task needs of the place where the task works.

use std::{fs, os::unix::fs::DirBuilderExt, path::PathBuf, sync::Arc};

use crate::{
	GitError, Repository, TaskId, agent,
	engine::State,
	sandbox::{Enclosure, Wall, WallError},
};

/// Where a task works, and the wall around it.
#[derive(Clone)]
pub(crate) struct Ground {
	pub wall: Arc<Enclosure>,
	/// The folder of the project in the copy of the task.
	pub folder: PathBuf,
	/// Of Astreo and only for this task, and what is behind the wall can read it.
	pub private: PathBuf,
}

/// Why there is no such place.
#[derive(Clone, Debug, PartialEq)]
pub enum NoGround {
	/// The task has not begun, so it has no copy of the project.
	NotBegun,
	Copy(GitError),
	Wall(WallError),
}

impl State {
	/// Finds where the task works, out of the engine's thread, and then does `apply` in it.
	///
	/// This puts up a wall of its own around the copy of the task. Whoever has the one of the agent
	/// gives that one here instead, so that the server is also the agent's, and calls
	/// [`State::leave_web`] before it falls.
	pub(super) fn ground(
		&self,
		task: TaskId,
		apply: impl FnOnce(&mut State, Result<Ground, NoGround>) + Send + 'static,
	) {
		let known = self.data.world.task(task).and_then(|known| {
			let project = self.data.world.project(known.project)?;
			Some((project.path.clone(), known.branch.clone()))
		});
		let data = self.webs.data.clone();
		let work = move || {
			let ((project, branch), data) = known.zip(data).ok_or(NoGround::NotBegun)?;
			let branch = branch.ok_or(NoGround::NotBegun)?;
			let copies = Repository::open(&project, &data.join("copies"))
				.and_then(|repository| repository.copies())
				.map_err(NoGround::Copy)?;
			let copy = copies.into_iter().find(|copy| copy.branch == branch);
			let copy = copy.ok_or(NoGround::NotBegun)?;
			let private = data.join("tasks").join(task.0.to_string());
			fs::DirBuilder::new()
				.recursive(true)
				.mode(0o700)
				.create(&private)
				.map_err(|error| NoGround::Wall(error.into()))?;
			let mut wall = Wall::new(&copy.root, &private);
			wall.branch = Some(copy.branch);
			wall.path = agent::person_path();
			let libraries = ["registry.npmjs.org", "registry.yarnpkg.com"];
			wall.hosts = libraries
				.iter()
				.map(|host| host.parse().expect("they are names of hosts"))
				.collect();
			Ok(Ground {
				wall: Arc::new(Enclosure::raise(wall).map_err(NoGround::Wall)?),
				folder: copy.folder,
				private,
			})
		};
		self.work("web", work, apply);
	}
}
