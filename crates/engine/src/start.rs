//! How a task starts: its title, and what has to be ready before its agent can work.

use std::{
	path::{Path, PathBuf},
	sync::Arc,
	time::SystemTime,
};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
	Agent, Entry, Failure, GitError, ProjectId, Repository, Start, Task, TaskId, TaskState, Update,
	WorkCopy, engine::State,
};

/// Why a task could not start. It is said in its conversation, and the task stays paused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartFailure {
	/// The project's folder is not where it was.
	NoFolder {
		path: PathBuf,
	},
	/// There is no `git` in this computer.
	NoGit,
	NotARepository,
	/// A repository without a commit has nothing to make a copy of.
	NoCommits,
	/// The repository belongs to another user of the computer.
	NotOwned,
	/// Another git is working in it.
	Busy,
	/// Anything else, as the system says it.
	Other {
		detail: String,
	},
}

impl StartFailure {
	fn of_git(error: GitError, project: &Path) -> Self {
		match error {
			GitError::NoGit => Self::NoGit,
			GitError::NotARepository => Self::NotARepository,
			GitError::NoCommits => Self::NoCommits,
			GitError::NotOwned => Self::NotOwned,
			GitError::Busy => Self::Busy,
			GitError::Gone => Self::NoFolder {
				path: project.to_path_buf(),
			},
			GitError::Failed(detail) => Self::Other { detail },
			other => Self::Other {
				detail: format!("{other:?}"),
			},
		}
	}
}

/// The branches a task of a project can start from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bases {
	/// The one of [`Start::DefaultBranch`].
	pub default: Option<String>,
	/// The one of [`Start::CheckedOut`], when it is not the same.
	pub checked_out: Option<String>,
}

/// What a task was asked to start with, kept until it has started.
struct Order {
	base: Start,
	copy: Option<WorkCopy>,
}

impl State {
	/// Makes a task of what the person wrote, tells the window where it is and begins to start it.
	pub(crate) fn new_task(
		&mut self,
		project: ProjectId,
		text: &str,
		agent: Agent,
		model: Option<&str>,
		base: Start,
	) {
		let text = text.trim();
		if text.is_empty() {
			return;
		}
		let id = self.ids.next_task(&self.data.world);
		let Some(known) = self.project_mut(project) else {
			return;
		};
		let task = Task {
			id,
			project,
			title: title(text),
			agent,
			state: TaskState::Paused,
			changed_at: SystemTime::now(),
			branch: None,
		};
		Arc::make_mut(known).tasks.insert(0, Arc::new(task));
		let conversation = Arc::make_mut(self.data.conversations.entry(id).or_default());
		conversation
			.entries
			.push(Arc::new(Entry::Person { text: text.into() }));
		// What is kept next to a task needs the task to be there.
		self.save();
		self.keep(|db| {
			db.execute(
				"INSERT INTO starts (task, base, model) VALUES (?1, ?2, ?3)",
				params![id.0, to_json(&base), model],
			)
		});
		self.set_draft(project, "");
		self.tell_world();
		self.tell_conversation(id);
		self.tell(Update::Started(id));
		self.start_task(id);
	}

	/// Goes on with the tasks that were starting when Astreo closed. One that could not start waits
	/// for the person.
	pub(crate) fn resume_starts(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let waiting = (|| -> rusqlite::Result<Vec<i64>> {
			store
				.db()
				.prepare("SELECT task FROM starts WHERE copy IS NULL")?
				.query_map([], |row| row.get(0))?
				.collect()
		})();
		for id in waiting.unwrap_or_default().into_iter().map(TaskId) {
			if self.data.world.task(id).is_some()
				&& self.load_conversation(id)
				&& !self.data.conversations[&id]
					.entries
					.iter()
					.any(|entry| matches!(**entry, Entry::NotStarted(_)))
			{
				self.start_task(id);
			}
		}
	}

	/// Everything a task needs before its agent works, in order. Each step is done outside this
	/// thread and calls the next one when it is back. One that fails says it in the conversation and
	/// leaves the task paused, and asking again starts from that step.
	pub(crate) fn start_task(&mut self, id: TaskId) {
		let Some(copies) = self
			.store
			.as_ref()
			.map(|store| store.folder().join("copies"))
		else {
			return;
		};
		let Some(task) = self.data.world.task(id).cloned() else {
			return;
		};
		let (Some(project), Some(order)) = (
			self.data.world.project(task.project).cloned(),
			self.order(id),
		) else {
			return;
		};
		self.forget_not_started(id);
		if let Some(copy) = order.copy {
			self.copied(id, &copy);
			return;
		}
		self.work(
			"copy project",
			move || {
				Repository::open(&project.path, &copies)
					.and_then(|repository| repository.create(&task.title, order.base))
					.map_err(|error| StartFailure::of_git(error, &project.path))
			},
			move |state, made| match made {
				Ok(copy) => state.keep_copy(id, &copy),
				Err(failure) => state.not_started(id, failure),
			},
		);
	}

	fn keep_copy(&mut self, id: TaskId, copy: &WorkCopy) {
		self.keep(|db| {
			db.execute(
				"UPDATE starts SET copy = ?2 WHERE task = ?1",
				params![id.0, to_json(copy)],
			)
		});
		self.copied(id, copy);
	}

	/// The task has a copy of the project to work in.
	fn copied(&mut self, id: TaskId, copy: &WorkCopy) {
		self.change_task(id, |task| task.branch = Some(copy.branch.clone()));
		// The next step is the session of the agent: in `copy.folder`, with the model in the row of
		// `starts` and the first message of the conversation. What keeps it from opening goes to
		// `not_started`. Until then nothing works in the task, and that is what paused means.
	}

	fn not_started(&mut self, id: TaskId, failure: StartFailure) {
		if !self.load_conversation(id) {
			return;
		}
		let conversation = Arc::make_mut(self.data.conversations.entry(id).or_default());
		conversation
			.entries
			.push(Arc::new(Entry::NotStarted(failure)));
		self.tell_conversation(id);
	}

	fn forget_not_started(&mut self, id: TaskId) {
		if !self.load_conversation(id) {
			return;
		}
		let Some(conversation) = self.data.conversations.get_mut(&id) else {
			return;
		};
		let failed = |entry: &Arc<Entry>| matches!(**entry, Entry::NotStarted(_));
		if conversation.entries.iter().any(failed) {
			Arc::make_mut(conversation)
				.entries
				.retain(|entry| !failed(entry));
			self.tell_conversation(id);
		}
	}

	fn order(&self, id: TaskId) -> Option<Order> {
		self.store
			.as_ref()?
			.db()
			.query_row(
				"SELECT base, copy FROM starts WHERE task = ?1",
				[id.0],
				|row| {
					let base: String = row.get(0)?;
					let copy: Option<String> = row.get(1)?;
					Ok(Order {
						base: serde_json::from_str(&base).unwrap_or(Start::DefaultBranch),
						copy: copy.and_then(|copy| serde_json::from_str(&copy).ok()),
					})
				},
			)
			.optional()
			.ok()?
	}

	/// Tells the branches a task of a project can start from, or why none can.
	pub(crate) fn look_at_bases(&self, id: ProjectId) {
		let (Some(project), Some(store)) = (self.data.world.project(id), &self.store) else {
			return;
		};
		let path = project.path.clone();
		let copies = store.folder().join("copies");
		self.work(
			"look at branches",
			move || bases(&path, &copies).map_err(|error| StartFailure::of_git(error, &path)),
			move |state, found| state.tell(Update::Bases(id, found)),
		);
	}

	/// Looks for the agents of this computer that Astreo can work with.
	pub(crate) fn find_agents(&self) {
		if self.store.is_none() {
			self.tell(Update::Agents(self.data.agents.clone()));
			return;
		}
		self.work(
			"find agents",
			|| {
				[Agent::Claude, Agent::Codex]
					.into_iter()
					.filter_map(|agent| crate::agent::find(agent).ok())
					.map(|found| Available {
						agent: found.agent,
						models: Arc::default(),
					})
					.collect::<Vec<_>>()
			},
			|state, found| state.tell(Update::Agents(found.into())),
		);
	}

	/// Keeps what the person is writing for a project and has not sent.
	pub(crate) fn set_draft(&mut self, project: ProjectId, text: &str) {
		self.keep(|db| {
			if text.is_empty() {
				db.execute("DELETE FROM drafts WHERE project = ?1", [project.0])
			} else {
				db.prepare_cached(
					"INSERT OR REPLACE INTO drafts (project, text)
					SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
				)?
				.execute(params![project.0, text])
			}
		});
	}

	pub(crate) fn tell_drafts(&self) {
		let Some(store) = &self.store else {
			return;
		};
		let drafts = (|| -> rusqlite::Result<Vec<(ProjectId, String)>> {
			store
				.db()
				.prepare("SELECT project, text FROM drafts")?
				.query_map([], |row| Ok((ProjectId(row.get(0)?), row.get(1)?)))?
				.collect()
		})();
		match drafts {
			Ok(drafts) => self.tell(Update::Drafts(drafts)),
			Err(error) => self.tell(Update::Failed(Failure::Store(error.into()))),
		}
	}

	fn keep(&self, write: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<usize>) {
		if let Some(store) = &self.store
			&& let Err(error) = write(store.db())
		{
			self.tell(Update::Failed(Failure::Store(error.into())));
		}
	}
}

/// An agent of this computer a task can be given to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
	pub agent: Agent,
	/// The best one first. Empty while nobody has asked the agent for them.
	pub models: Arc<[crate::agent::Model]>,
}

fn bases(project: &Path, copies: &Path) -> Result<Bases, GitError> {
	let repository = Repository::open(project, copies)?;
	let default = repository.branch_of(Start::DefaultBranch)?;
	let checked_out = repository
		.branch_of(Start::CheckedOut)?
		.filter(|branch| Some(branch) != default.as_ref());
	Ok(Bases {
		default,
		checked_out,
	})
}

fn to_json(value: &impl Serialize) -> Option<String> {
	serde_json::to_string(value).ok()
}

/// As many letters as fit in the bar of a task without looking like a paragraph.
const LONGEST_TITLE: usize = 60;
/// A first sentence shorter than this is a greeting more often than what the task is about.
const SHORTEST_SENTENCE: usize = 12;

/// What a task is called until somebody gives it a better name: the first line of what was asked.
fn title(text: &str) -> String {
	let mut lines = text
		.lines()
		.map(plain)
		.filter(|line| !line.is_empty())
		.take(200)
		.collect::<Vec<_>>();
	let first = lines
		.iter()
		.position(|line| line.contains(char::is_alphanumeric))
		.unwrap_or(0);
	if lines.is_empty() {
		return text.graphemes(true).take(LONGEST_TITLE).collect();
	}
	shorten(&lines.swap_remove(first))
}

/// A line without the marks of Markdown and with single spaces. Only its beginning counts.
fn plain(line: &str) -> String {
	let line: String = line.chars().take(1000).collect();
	let mut line = line.trim();
	if line.starts_with("```") || line.starts_with("~~~") {
		return String::new();
	}
	loop {
		let rest = line.trim_start_matches(['#', '>']);
		let rest = ["- [ ] ", "- ", "* ", "+ "]
			.into_iter()
			.find_map(|mark| rest.trim_start().strip_prefix(mark))
			.unwrap_or(rest)
			.trim_start();
		if rest.len() == line.len() {
			break;
		}
		line = rest;
	}
	let line = line.replace("**", "").replace('`', "");
	line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shorten(line: &str) -> String {
	let pieces: Vec<(usize, &str)> = line
		.grapheme_indices(true)
		.take(LONGEST_TITLE + 1)
		.collect();
	if pieces.len() <= LONGEST_TITLE {
		return without_end(line).to_owned();
	}
	let sentence = pieces.iter().enumerate().find(|(number, (at, piece))| {
		let ends = match *piece {
			"。" | "！" | "？" => true,
			"." | "!" | "?" | ":" | ";" => line[at + piece.len()..].starts_with(' '),
			_ => false,
		};
		ends && *number + 1 >= SHORTEST_SENTENCE
	});
	if let Some((_, (at, piece))) = sentence {
		return without_end(&line[..at + piece.len()]).to_owned();
	}
	let end = pieces[LONGEST_TITLE - 1].0;
	let cut = match line[..end].rfind(' ') {
		Some(space) if space * 2 > end => space,
		_ => end,
	};
	let kept = line[..cut].trim_end_matches(|c: char| c.is_whitespace() || ",;:.(-–—".contains(c));
	format!("{kept}…")
}

/// A title says nothing with its last full stop, but it does with the other marks.
fn without_end(line: &str) -> &str {
	if line.ends_with("...") {
		return line;
	}
	line.trim_end_matches(['.', ':', ';', ',', '。', ' '])
}

#[cfg(test)]
mod tests;
