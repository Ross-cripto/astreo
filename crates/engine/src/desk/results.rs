//! What a task leaves to see: what its turn made, under its answer, and what its agent looked at, for
//! the audit.

use std::time::{Duration, SystemTime};

use super::Stage;
use crate::{
	TaskId,
	agent::Now,
	audit::{Opened, What},
	engine::State,
	previews::{self, Making},
};

/// How many files of a turn are shown, and how many are looked at to find them.
const SHOWN: usize = 3;
const LOOKED_AT: usize = 12;
/// A file can have a time a little before the clock that said when the turn began.
const EARLY: Duration = Duration::from_secs(1);

/// Which part of the work has results that are not shown yet.
#[derive(Default)]
pub(super) struct Results {
	/// When the work began that has not been looked at: it can take more than one turn.
	since: Option<SystemTime>,
	/// Until when it has been.
	done: Option<SystemTime>,
	due: Option<Due>,
}

#[derive(Clone, Copy)]
struct Due {
	since: SystemTime,
	until: SystemTime,
	/// How many entries the conversation had.
	before: usize,
}

impl Results {
	/// Its last turn started then.
	pub(super) fn began(&mut self, turn: Option<SystemTime>) {
		if self.since.is_none() {
			self.since = turn.filter(|turn| self.done.is_none_or(|done| *turn > done));
		}
	}

	/// The person said something: what was not shown by now is left.
	pub(super) fn expect(&mut self) {
		self.due = None;
	}
}

impl State {
	/// The agent came to rest, and nothing was asked of it on the way.
	pub(super) fn end_results(&mut self, task: TaskId) {
		let before = self.data.conversations.get(&task);
		let before = before.map_or(0, |conversation| conversation.entries.len());
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let went_well = match &place.desk.now {
			Now::Idle { trouble } => trouble.is_none(),
			_ => return,
		};
		let (Some(since), Some(until)) = (place.results.since, place.handed.rested) else {
			return;
		};
		if place.desk.unsent > 0 || until < since {
			return;
		}
		place.results.since = None;
		place.results.done = Some(until);
		place.results.due = went_well.then_some(Due {
			since,
			until,
			before,
		});
		self.show_results(task);
	}

	/// Shows what the last turn made, once the files it wrote are known.
	pub(super) fn show_results(&mut self, task: TaskId) {
		let Some(due) = self.places.of.get(&task).and_then(|it| it.results.due) else {
			return;
		};
		let Some(review) = self.data.reviews.get(&task) else {
			return;
		};
		let from = due.since.checked_sub(EARLY).unwrap_or(due.since);
		let made: Vec<String> = review
			.facts
			.log
			.iter()
			.rev()
			.filter(|fact| (from..=due.until).contains(&fact.at))
			.filter_map(|fact| match &fact.what {
				What::Edited { path } if previews::is_result(path) => Some(path.clone()),
				_ => None,
			})
			.take(LOOKED_AT)
			.collect();
		if made.is_empty() {
			return;
		}
		let Some(making) = self.making(task) else {
			return;
		};
		if let Some(place) = self.places.of.get_mut(&task) {
			place.results.due = None;
		}
		self.work(
			"results",
			move || {
				let found = made.into_iter().filter_map(|path| {
					let previews = making.of(&path)?;
					Some((path, previews))
				});
				found.take(SHOWN).collect::<Vec<_>>()
			},
			move |state, found| {
				let Some((first, _)) = found.first() else {
					return;
				};
				let file = first.rsplit('/').next().unwrap_or(first);
				let name = match found.len() {
					1 => file.to_owned(),
					count => format!("{file} +{}", count - 1),
				};
				let first = first.clone();
				// A file alone shows its two pages, and several show the first of each.
				let pages = if found.len() == 1 { 2 } else { 1 };
				let (mut previews, mut paths) = (Vec::new(), Vec::new());
				for (path, drawn) in found {
					let drawn: Vec<_> = drawn.into_iter().take(pages).collect();
					paths.extend(drawn.iter().map(|_| path.clone()));
					previews.extend(drawn);
				}
				// Nothing here could draw them, and the name still leads to the first.
				if paths.is_empty() {
					paths.push(first);
				}
				if let Some(place) = state.places.of.get(&task)
					&& let Stage::On(session) = &place.stage
				{
					session.leaves(name, previews, paths, due.before);
				}
			},
		);
	}

	/// What the agent looked at counts for the audit: a page of what the task serves, or a file that
	/// the work made.
	pub(super) fn note_opened(&mut self, task: TaskId, opened: Vec<(SystemTime, String)>) {
		let (pages, files): (Vec<_>, Vec<_>) = opened
			.into_iter()
			.partition(|(_, name)| name.contains("://"));
		let fact = |name, previews| {
			What::Opened(Opened {
				name,
				good: true,
				previews,
			})
		};
		let pages = pages
			.into_iter()
			.map(|(at, name)| (at, fact(name, Vec::new())));
		self.add_facts(task, pages.collect());
		let Some(making) = self.making(task).filter(|_| !files.is_empty()) else {
			return;
		};
		self.work(
			"opened",
			move || {
				let found = files.into_iter().filter_map(|(at, path)| {
					let previews = making.of(&path)?;
					Some((at, path, previews))
				});
				found.collect::<Vec<_>>()
			},
			move |state, found| {
				let facts = found
					.into_iter()
					.map(|(at, path, previews)| (at, fact(path, previews)));
				state.add_facts(task, facts.collect());
				if state.set_ready(task) {
					state.tell_conversation(task);
				}
			},
		);
	}

	fn making(&self, task: TaskId) -> Option<Making> {
		let copy = self.places.of.get(&task)?.kept.copy.as_ref()?;
		let data = &self.places.tools.as_ref()?.data;
		Some(Making {
			folder: copy.folder.clone(),
			base: copy.base.clone(),
			into: data.join(previews::FOLDER).join(task.0.to_string()),
			draws_pdf: !self.is_of_others(task),
		})
	}
}
