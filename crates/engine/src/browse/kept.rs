//! The commits of each task, kept for when git can't tell them any more: once its work is in the
//! main branch nothing there says which task it was.
//!
//! Only what git or GitHub say is kept, never what a message claims, which anyone can write.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
};

use rusqlite::params;

use super::place::{Place, Source};
use crate::{
	Agent, ProjectId, StoreError, TaskId, Update,
	engine::State,
	project::cli::{git, git_told},
	store::Store,
};

/// A task longer than this is not looked at whole: only its last commits are known as its own.
const MOST_OF_TASK: &str = "--max-count=2000";

/// What git says of a commit to know it again: who made it, when and what for. A rebase keeps it.
const FORMAT: &str = "--format=%H%x00%P%x00%ae %at %s";

/// A commit that is of a task.
#[derive(Clone, Debug)]
pub(super) struct Kept {
	pub(super) task: TaskId,
	pub(super) title: String,
	pub(super) agent: Agent,
	pub(super) commit: String,
	/// None until git here has it.
	pub(super) stamp: Option<String>,
	/// It is what GitHub merged the pull request into, and what came with it is still to be found.
	pub(super) merged: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Noted {
	pub(super) commit: String,
	pub(super) stamp: String,
	parents: Vec<String>,
}

fn log(folder: &Path, args: &[&str]) -> Option<Vec<Noted>> {
	let mut all = vec!["log", FORMAT];
	all.extend(args);
	all.push("--");
	let said = git(folder, &all).ok()?;
	let told = String::from_utf8_lossy(&said);
	let noted = told.lines().filter_map(|line| {
		let mut parts = line.splitn(3, '\0');
		Some(Noted {
			commit: parts.next()?.to_owned(),
			parents: parts
				.next()?
				.split_whitespace()
				.map(str::to_owned)
				.collect(),
			stamp: parts.next()?.to_owned(),
		})
	});
	Some(noted.collect())
}

/// The commits that are on the branch of a task and neither in main nor from before it began.
pub(super) fn own(folder: &Path, branch: &str, main: &str, base: Option<&str>) -> Vec<Noted> {
	let branch = format!("refs/heads/{branch}");
	let mut args = vec![MOST_OF_TASK, &branch, "--not", main];
	args.extend(base);
	// A task without its branch has no commits of its own.
	log(folder, &args).unwrap_or_default()
}

/// What a merged pull request put in the main branch, from the commit GitHub says it was merged
/// into. None while git here does not have that commit.
///
/// A merge commit brings the branch. A rebase leaves copies of the commits of the task, one after
/// the other and ending there. A squash is only that commit.
pub(super) fn landed(folder: &Path, merged: &str, of_task: &[&str]) -> Option<Vec<Noted>> {
	let asked = format!("{merged}\n").into_bytes();
	let there = git_told(
		folder,
		&["cat-file", "--batch-check=%(objecttype)"],
		Some(asked),
	)
	.ok()?;
	if there.trim_ascii() != b"commit" {
		return None;
	}
	let line = log(folder, &["--first-parent", MOST_OF_TASK, merged])?;
	let first = line.first()?.clone();
	if first.parents.len() > 1 {
		let range = format!("{merged}^1..{merged}^2");
		let mut brought = log(folder, &[MOST_OF_TASK, &range])?;
		brought.push(first);
		return Some(brought);
	}
	let mut left: HashMap<&str, usize> = HashMap::new();
	for stamp in of_task {
		*left.entry(stamp).or_default() += 1;
	}
	let mut take = |noted: &Noted| {
		let left = left.get_mut(noted.stamp.as_str()).filter(|left| **left > 0);
		left.map(|left| *left -= 1).is_some()
	};
	let mut found = vec![first];
	if take(&found[0]) {
		found.extend(line.into_iter().skip(1).take_while(take));
	}
	Some(found)
}

/// What git finds now of the commits of some tasks, which was not kept.
#[derive(Debug, Default)]
pub(super) struct Found(Vec<(TaskId, Noted)>);

impl Found {
	pub(super) fn add(&mut self, known: &HashSet<(TaskId, &str)>, task: TaskId, noted: Noted) {
		if !known.contains(&(task, noted.commit.as_str())) {
			self.0.push((task, noted));
		}
	}

	/// What was merged and is only now looked into is told again, to be marked as done.
	pub(super) fn add_landed(&mut self, task: TaskId, noted: Noted) {
		self.0.push((task, noted));
	}

	pub(super) fn is_empty(&self) -> bool {
		self.0.is_empty()
	}

	pub(super) fn iter(&self) -> impl Iterator<Item = (TaskId, &Noted)> {
		self.0.iter().map(|(task, noted)| (*task, noted))
	}
}

impl Store {
	/// Those of all the tasks of a project, the closed ones too, the first task first.
	pub(super) fn kept_commits(&self, project: ProjectId) -> Result<Vec<Kept>, StoreError> {
		let kept = self
			.db()
			.prepare_cached(
				"SELECT task, title, agent, commit_id, stamp, merged FROM task_commits
				JOIN tasks ON id = task WHERE project = ?1 ORDER BY task",
			)?
			.query_map([project.0], |row| {
				let agent: String = row.get(2)?;
				Ok((
					row.get(0)?,
					row.get(1)?,
					agent,
					row.get(3)?,
					row.get(4)?,
					row.get(5)?,
				))
			})?
			.collect::<Result<Vec<_>, _>>()?;
		// One written by something else names no agent, and is left out.
		let kept = kept
			.into_iter()
			.filter_map(|(task, title, agent, commit, stamp, merged)| {
				Some(Kept {
					task: TaskId(task),
					title,
					agent: serde_json::from_str(&agent).ok()?,
					commit,
					stamp,
					merged,
				})
			});
		Ok(kept.collect())
	}

	pub(super) fn keep_commits<'a>(
		&self,
		commits: impl Iterator<Item = (TaskId, &'a Noted)>,
	) -> Result<(), StoreError> {
		let db = self.db().unchecked_transaction()?;
		{
			// A task can be gone by the time its commits are found.
			let mut keep = db.prepare_cached(
				"INSERT INTO task_commits (task, commit_id, stamp, merged)
				SELECT ?1, ?2, ?3, 0 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)
				ON CONFLICT (task, commit_id) DO UPDATE SET stamp = ?3, merged = 0",
			)?;
			for (task, noted) in commits {
				keep.execute(params![task.0, noted.commit, noted.stamp])?;
			}
		}
		Ok(db.commit()?)
	}

	fn keep_merged(&self, task: TaskId, commit: &str) -> Result<(), StoreError> {
		self.db().execute(
			"INSERT OR IGNORE INTO task_commits (task, commit_id, merged)
			SELECT ?1, ?2, 1 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)",
			params![task.0, commit],
		)?;
		Ok(())
	}
}

impl State {
	/// Keeps the commits that a task has now on its branch, before they get to the main one.
	pub(crate) fn note_commits(&mut self, task: TaskId) {
		let Some((folder, branch)) = self.data.world.projects.iter().find_map(|project| {
			let task = project.tasks.iter().find(|known| known.id == task)?;
			Some((project.path.clone(), task.branch.clone()?))
		}) else {
			return;
		};
		if self.store.is_none() {
			return;
		}
		let base = self.copy_of(task).ok().flatten().map(|copy| copy.base);
		self.work(
			"commits of a task",
			move || {
				let source = Source {
					folder: folder.clone(),
					branch: None,
				};
				let main = Place::find(&source, None).ok()?.main?;
				Some(own(&folder, &branch, &main, base.as_deref()))
			},
			move |state, found| {
				if let (Some(store), Some(found)) = (&state.store, found)
					&& let Err(error) = store.keep_commits(found.iter().map(|noted| (task, noted)))
				{
					state.tell(Update::Failed(error.into()));
				}
			},
		);
	}

	/// GitHub says which commit the pull request of a task was merged into.
	pub(crate) fn note_merged(&mut self, task: TaskId, commit: &str) {
		// It is given to git as a name, and only a whole one is.
		let is_name =
			matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
		if let Some(store) = &self.store
			&& is_name
			&& let Err(error) = store.keep_merged(task, commit)
		{
			self.tell(Update::Failed(error.into()));
		}
	}
}
