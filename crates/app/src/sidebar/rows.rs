//! Which rows the sidebar has, from top to bottom, and where a project goes when it is moved.

use std::{collections::HashSet, sync::Arc};

use astreo_engine::{Bot, Origin, Project, ProjectId, Task, World};

use super::{Filter, nothing};
use crate::Screen;

#[derive(Clone, Debug)]
pub enum Row {
	BotsLabel,
	Bot(Arc<Bot>),
	/// The way in to the bots without a row.
	OtherBots,
	ProjectsLabel,
	/// What there is before the first project.
	AddFirst,
	Project(Arc<Project>),
	Task(Arc<Task>),
	OthersLabel,
	/// Nothing passes the filter.
	Nothing,
	/// Nothing waits for the person.
	NothingWaits,
	/// Over the tasks at work, when nothing waits.
	OnTheWayLabel,
}

impl Row {
	/// Whether it is the row of the same thing, which may have changed.
	pub fn is_same(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Bot(a), Self::Bot(b)) => a.id == b.id,
			(Self::Project(a), Self::Project(b)) => a.id == b.id,
			(Self::Task(a), Self::Task(b)) => a.id == b.id,
			_ => std::mem::discriminant(self) == std::mem::discriminant(other),
		}
	}

	/// Whether the arrows stop at it.
	pub fn is_stop(&self) -> bool {
		!matches!(
			self,
			Self::BotsLabel
				| Self::ProjectsLabel
				| Self::OthersLabel
				| Self::Nothing
				| Self::NothingWaits
				| Self::OnTheWayLabel
		)
	}

	/// Whether it is the way in to what this screen shows.
	pub fn leads_to(&self, screen: Screen) -> bool {
		match (self, screen) {
			(Self::Bot(bot), Screen::Bot(id)) => bot.id == id,
			(Self::Project(project), Screen::Project(id, _)) => project.id == id,
			(Self::Task(task), Screen::Task(id)) => task.id == id,
			_ => false,
		}
	}
}

#[derive(Clone, Debug)]
pub struct Line {
	pub row: Row,
	/// The space over it, which depends on what is before.
	pub above: f32,
}

impl Line {
	pub fn is_same(&self, other: &Self) -> bool {
		self.above == other.above && self.row.is_same(&other.row)
	}
}

pub fn lines(world: &World, filter: Filter, folded: &HashSet<ProjectId>) -> Vec<Line> {
	let mut lines = Vec::new();
	let mut add = |row, above| lines.push(Line { row, above });
	let all = filter == Filter::All;

	let bots: Vec<_> = world.bots.iter().filter(|b| filter.takes_bot(b)).collect();
	if !bots.is_empty() {
		add(Row::BotsLabel, 8.);
		let mut above = 2.;
		for bot in bots.iter().filter(|bot| bot.pinned || !all) {
			add(Row::Bot((*bot).clone()), above);
			above = 1.;
		}
		if all && bots.iter().any(|bot| !bot.pinned) {
			add(Row::OtherBots, above + 4.);
		}
	}
	add(Row::ProjectsLabel, if bots.is_empty() { 6. } else { 13. });
	if world.projects.is_empty() {
		add(Row::AddFirst, 3.);
	}

	let (own, others) = world
		.projects
		.iter()
		.partition::<Vec<_>, _>(|p| p.origin == Origin::Own);
	let mut is_empty = bots.is_empty() && !world.projects.is_empty();
	let mut above = 3.;
	for (label, projects) in [(None, own), (Some(Row::OthersLabel), others)] {
		let mut label = label;
		for project in projects {
			let mut tasks = project
				.tasks
				.iter()
				.filter(|task| filter.takes_task(task))
				.peekable();
			if !all && tasks.peek().is_none() {
				continue;
			}
			if let Some(label) = label.take() {
				add(label, above + 6.);
				above = 3.;
			}
			is_empty = false;
			add(Row::Project(project.clone()), above);
			above = 7.;
			if !folded.contains(&project.id) {
				for task in tasks {
					add(Row::Task(task.clone()), 1.);
				}
			}
		}
	}
	if is_empty && filter == Filter::YourTurn {
		return nothing::lines(world);
	}
	if is_empty {
		add(Row::Nothing, 3.);
	}
	lines
}

/// Where a project ends when it is put before another one of its part of the list, or last in it.
/// `None` when it does not move.
pub fn place(world: &World, project: ProjectId, before: Option<ProjectId>) -> Option<usize> {
	let at = |id| world.projects.iter().position(|project| project.id == id);
	let from = at(project)?;
	let to = match before {
		Some(before) => at(before)?,
		None => {
			let origin = world.projects[from].origin;
			world.projects.iter().rposition(|p| p.origin == origin)? + 1
		}
	};
	// It leaves its place before taking the other.
	let to = if from < to { to - 1 } else { to };
	(to != from).then_some(to)
}

/// Where a project ends when it goes one up or one down in its part of the list.
pub fn step(world: &World, project: ProjectId, up: bool) -> Option<usize> {
	let projects = &world.projects;
	let from = projects.iter().position(|p| p.id == project)?;
	let origin = projects[from].origin;
	if up {
		projects[..from].iter().rposition(|p| p.origin == origin)
	} else {
		let next = projects[from + 1..]
			.iter()
			.position(|p| p.origin == origin)?;
		Some(from + 1 + next)
	}
}

#[cfg(test)]
mod tests {
	use astreo_engine::Look;

	use super::*;

	fn world(projects: &[(i64, Origin)]) -> World {
		let project = |&(id, origin): &(i64, Origin)| {
			Arc::new(Project {
				id: ProjectId(id),
				name: id.to_string(),
				path: format!("/{id}").into(),
				look: Look::ALL[0],
				origin,
				missing: false,
				git: true,
				tasks: Vec::new(),
			})
		};
		World {
			projects: projects.iter().map(project).collect(),
			..World::default()
		}
	}

	/// What the engine does with the place it is told.
	fn moved(world: &World, project: i64, to: Option<usize>) -> Vec<i64> {
		let mut ids: Vec<i64> = world.projects.iter().map(|p| p.id.0).collect();
		if let Some(to) = to {
			ids.retain(|id| *id != project);
			ids.insert(to, project);
		}
		ids
	}

	#[test]
	fn projects_move_only_among_those_of_their_part() {
		use Origin::{Others, Own};
		let world = world(&[(1, Own), (2, Others), (3, Own), (4, Own), (5, Others)]);
		let put = |id, before: Option<i64>| {
			moved(
				&world,
				id,
				place(&world, ProjectId(id), before.map(ProjectId)),
			)
		};
		assert_eq!(put(4, Some(1)), [4, 1, 2, 3, 5]);
		assert_eq!(put(1, Some(4)), [2, 3, 1, 4, 5]);
		assert_eq!(put(1, None), [2, 3, 4, 1, 5]);
		assert_eq!(put(2, None), [1, 3, 4, 5, 2]);
		assert_eq!(place(&world, ProjectId(4), None), None);
		assert_eq!(place(&world, ProjectId(3), Some(ProjectId(4))), None);

		let go = |id, up| moved(&world, id, step(&world, ProjectId(id), up));
		assert_eq!(go(3, true), [3, 1, 2, 4, 5]);
		assert_eq!(go(1, false), [2, 3, 1, 4, 5]);
		assert_eq!(go(5, true), [1, 5, 2, 3, 4]);
		assert_eq!(step(&world, ProjectId(1), true), None);
		assert_eq!(step(&world, ProjectId(4), false), None);
	}
}
