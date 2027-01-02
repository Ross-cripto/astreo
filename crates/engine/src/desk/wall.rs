//! The wall of a task: its copy is brought, the wall goes up around it and takes what changes.

use std::{mem, sync::Arc};

use super::{
	Barrier, Halt, Stage,
	apart::{Walls, packages},
	bring::{self, Folders, Job},
	guard::Scene,
};
use crate::{
	GitError, Origin, ProjectId, StoreError, TaskId, Update, WorkCopy,
	engine::PANICKED,
	engine::State,
	others,
	sandbox::WallError,
	sandbox::{Enclosure, HostRule},
};

impl State {
	/// Does `then` with the wall of the task when it is up, or with what was in the way. It is not done
	/// if the place is left before.
	pub(crate) fn with_wall(
		&mut self,
		task: TaskId,
		then: impl FnOnce(&mut State, Result<Arc<Enclosure>, Halt>) + Send + 'static,
	) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.waiting.push(Box::new(then));
		self.raise_wall(task);
		self.give_wall(task);
	}

	/// Does nothing while the wall is not up.
	fn give_wall(&mut self, task: TaskId) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let Barrier::Up(walls) = &place.wall else {
			return;
		};
		let wall = walls.code.clone();
		for then in mem::take(&mut place.waiting) {
			then(self, Ok(wall.clone()));
		}
	}

	/// Whether a task is getting its first copy, which nobody knows yet that is of it.
	pub(crate) fn is_making_copies(&self) -> bool {
		let mut places = self.places.of.values();
		places.any(|place| matches!(place.wall, Barrier::Rising) && place.kept.copy.is_none())
	}

	/// Brings the copy of the task and puts its wall up, if it is not there nor coming. What waits for
	/// it starts then.
	pub(super) fn raise_wall(&mut self, task: TaskId) {
		let Some(data) = self.places.tools.as_ref().map(|tools| tools.data.clone()) else {
			return;
		};
		let Some((project, title)) = self.data.world.task(task).and_then(|task| {
			let project = self.data.world.project(task.project)?;
			Some((project.path.clone(), task.title.clone()))
		}) else {
			return;
		};
		let rise = self.places.turns + 1;
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if !matches!(place.wall, Barrier::Down) {
			return;
		}
		place.wall = Barrier::Rising;
		place.rise = rise;
		self.places.turns = rise;
		if mem::replace(&mut place.copying, true) {
			return;
		}
		let known = place.kept.copy.clone();
		let base = (place.kept.base.clone()).unwrap_or(crate::Start::CheckedOut);
		// In one of others only its main branch is here, as it was the last time it was brought.
		let theirs = self.theirs_of(task).map(|it| it.default_branch.clone());
		let theirs = theirs.filter(|_| known.is_none());
		let base = theirs
			.as_ref()
			.map_or(base, |_| crate::Start::DefaultBranch);
		let folders = Folders::new(data, task);
		let copies = folders.copies.clone();
		let lost = folders.clone();
		self.work_or(
			"copy",
			move || {
				if let Some(branch) = theirs {
					others::refresh(&project, &branch);
				}
				bring::copy(&project, &copies, &title, base, known)
			},
			move |state, copy| state.copied(task, folders, copy),
			move |state| state.copied(task, lost, Err(GitError::Failed(PANICKED.into()))),
		);
	}

	fn copied(&mut self, task: TaskId, folders: Folders, copy: Result<WorkCopy, GitError>) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if let (Ok(copy), None) = (&copy, &place.kept.copy) {
			// Closed or not, the next start goes on with it.
			place.kept.copy = Some(copy.clone());
		}
		place.copying = false;
		if !matches!(place.wall, Barrier::Rising) {
			return;
		}
		let rise = place.rise;
		let copy = match copy {
			Ok(copy) => copy,
			Err(error) => return self.no_wall(task, Halt::Copy(error)),
		};
		place.kept.copy = Some(copy.clone());
		let Some(known) = self.data.world.task(task) else {
			return;
		};
		let agent = known.agent;
		if known.branch.as_ref() != Some(&copy.branch) {
			let branch = copy.branch.clone();
			self.change_task(task, |task| task.branch = Some(branch));
		}
		self.watch(task);
		let others = self.is_of_others(task);
		if others && !Origin::Others.takes(agent) {
			return self.no_wall(task, Halt::NeedsShell);
		}
		let keys = (!others).then(|| Arc::new(self.task_keys(task, agent)));
		let packages = self.packages(task, &copy);
		if let Some(place) = self.places.of.get_mut(&task) {
			place.keys.clone_from(&keys);
		}
		let job = Job {
			agent,
			copy,
			folders,
			keys,
			others,
			packages,
			objects: None,
		};
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.of.get_mut(&task)) else {
			return;
		};
		let raise = tools.raise;
		let raise = place.in_turn(move || raise(&job));
		self.work_or(
			"wall",
			raise,
			move |state, raised| state.raised(task, rise, raised),
			move |state| {
				let halt = Halt::Wall(WallError::Rejected(PANICKED.into()));
				state.raised(task, rise, Err(halt));
			},
		);
	}

	/// The code of the task is of people that the person does not answer for.
	pub(crate) fn is_of_others(&self, task: TaskId) -> bool {
		let project = self.data.world.task(task).map(|task| task.project);
		let project = project.and_then(|project| self.data.world.project(project));
		project.is_some_and(|project| project.origin == Origin::Others)
	}

	/// The registries that the person lets the code of others reach.
	fn packages(&self, task: TaskId, copy: &WorkCopy) -> Vec<HostRule> {
		let Some(project) = self.data.world.task(task).map(|task| task.project) else {
			return Vec::new();
		};
		let Ok(harness) = self.harness(project) else {
			return Vec::new();
		};
		let place = Scene::new(project, copy, &copy.root).place;
		packages(&harness, &place)
	}

	fn raised(&mut self, task: TaskId, rise: u64, raised: Result<Walls, Halt>) {
		let place = self.places.of.get_mut(&task);
		let Some(place) = place.filter(|place| place.rise == rise) else {
			self.places.end(move || drop(raised));
			return;
		};
		match raised {
			Ok(walls) => {
				place.wall = Barrier::Up(walls);
				self.renew_keys(task);
				self.bring_agent(task);
				self.run_terminals(task);
				self.give_wall(task);
			}
			Err(halt) => self.no_wall(task, halt),
		}
	}

	fn no_wall(&mut self, task: TaskId, halt: Halt) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		place.wall = Barrier::Down;
		place.rise = 0;
		let agent_waits = matches!(place.stage, Stage::Starting);
		let waiting = mem::take(&mut place.waiting);
		self.fail_terminals(task, &halt);
		for then in waiting {
			then(self, Err(halt.clone()));
		}
		if agent_waits {
			self.halt(task, halt);
		}
	}

	/// The person changed what holds in the projects: for the agents at work, from now on.
	pub(crate) fn change_limits(&self) {
		for (task, place) in &self.places.of {
			let project = self.data.world.task(*task).map(|task| task.project);
			let Some(project) = project else {
				continue;
			};
			let harness = self.harness(project).ok();
			let permissions = self.permissions(project);
			place.guard.change(|rules| {
				rules.harness = harness;
				(rules.searches, rules.starts_web) = (permissions.searches, permissions.starts_web);
			});
			if self.is_of_others(*task)
				&& let (Barrier::Up(walls), Some(copy)) = (&place.wall, &place.kept.copy)
			{
				walls.code.set_hosts(self.packages(*task, copy));
			}
			if let Stage::On(session) = &place.stage {
				session.rules_changed();
			}
		}
	}

	/// The keys of a project are others: for its tasks with a wall, from now on.
	pub(crate) fn give_keys(&mut self, project: ProjectId) {
		let of_it = |task: &&TaskId| {
			self.data
				.world
				.task(**task)
				.is_some_and(|it| it.project == project)
		};
		let tasks: Vec<_> = self.places.of.keys().filter(of_it).copied().collect();
		for task in tasks {
			if let Some(keys) = self
				.places
				.of
				.get(&task)
				.and_then(|place| place.keys.clone())
			{
				keys.set(self.keys_of(task));
				self.renew_keys(task);
			}
		}
	}

	/// Makes the wall of a task take the keys that there are now. What changes while it goes up would be
	/// missed otherwise.
	fn renew_keys(&self, task: TaskId) {
		if self.is_of_others(task) {
			return;
		}
		let Some(Barrier::Up(walls)) = self.places.of.get(&task).map(|place| &place.wall) else {
			return;
		};
		let wall = Arc::downgrade(&walls.agent);
		self.work(
			"renew keys",
			move || wall.upgrade().map_or(Ok(()), |wall| wall.renew_keys()),
			|state, renewed| {
				if let Err(error) = renewed {
					state.tell(Update::Failed(StoreError::from(error).into()));
				}
			},
		);
	}
}
