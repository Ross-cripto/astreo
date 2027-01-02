//! How a task starts: what is written before there is one, what it can start from and its title. Its
//! copy of the project and its agent are in [`desk`](crate::desk).

use std::{mem, path::Path, sync::Arc, time::SystemTime};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
	Agent, Entry, Failure, GitError, Note, Origin, ProjectId, Repository, Start, Task, TaskId,
	TaskState, Update, Written, agent::Model, engine::State, git,
};

/// The branches a task of a project can start from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bases {
	/// The one of [`Start::DefaultBranch`].
	pub default: Option<String>,
	/// The one of [`Start::CheckedOut`], when it is not the same.
	pub checked_out: Option<String>,
	/// The rest, for [`Start::Branch`], the newest first.
	pub others: Vec<String>,
}

/// Something that the person is writing in a task and has not sent. There is one of each at most.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TaskDraft {
	Message(Written),
	/// What they would change of the plan, or of the part that says these words.
	Plan {
		part: Option<String>,
		text: String,
	},
	/// With the id of the note that it changes, if there was one.
	Note(Note),
}

impl TaskDraft {
	/// Another one of the same kind takes its place.
	pub fn is_like(&self, other: &Self) -> bool {
		mem::discriminant(self) == mem::discriminant(other)
	}

	pub fn is_empty(&self) -> bool {
		match self {
			Self::Message(text) => text.is_empty(),
			Self::Plan { text, .. } => text.is_empty(),
			Self::Note(note) => note.text.is_empty(),
		}
	}

	/// How it is kept.
	fn kind(&self) -> &'static str {
		match self {
			Self::Message(_) => "message",
			Self::Plan { .. } => "plan",
			Self::Note(_) => "note",
		}
	}
}

impl State {
	/// Makes a task of what the person wrote, tells the window where it is and begins to start it.
	pub(crate) fn new_task(
		&mut self,
		project: ProjectId,
		text: Written,
		agent: Agent,
		model: Option<Arc<str>>,
		base: Start,
	) {
		if let Some(id) = self.add_task(project, text, agent) {
			self.set_draft(project, &Written::default());
			self.tell(Update::Started(id));
			self.start_agent_from(id, base, model);
		}
	}

	/// A task that has what was asked and has not begun.
	pub(crate) fn add_task(
		&mut self,
		project: ProjectId,
		text: impl Into<Written>,
		agent: Agent,
	) -> Option<TaskId> {
		let text = text.into().trimmed();
		if text.is_empty() {
			return None;
		}
		let id = self.ids.next_task(&self.data.world);
		let known = self.project_mut(project)?;
		let task = Task {
			id,
			project,
			title: title(&text.plain()),
			agent,
			state: TaskState::Paused,
			changed_at: SystemTime::now(),
			branch: None,
		};
		Arc::make_mut(known).tasks.insert(0, Arc::new(task));
		let conversation = Arc::make_mut(self.data.conversations.entry(id).or_default());
		conversation.entries.push(Arc::new(Entry::Person { text }));
		self.tell_world();
		self.tell_conversation(id);
		Some(id)
	}

	/// A task where nothing was said, so nothing starts, at the end of its project.
	#[cfg(test)]
	pub(crate) fn make_task(&mut self, project: ProjectId, title: String, agent: Agent) {
		let task = Task {
			id: self.ids.next_task(&self.data.world),
			project,
			title,
			agent,
			state: TaskState::Paused,
			changed_at: SystemTime::now(),
			branch: None,
		};
		let project = Arc::make_mut(self.project_mut(project).unwrap());
		project.tasks.push(Arc::new(task));
		self.tell_world();
	}

	/// Tells the branches a task of a project can start from, or why none can.
	pub(crate) fn look_at_bases(&self, id: ProjectId) {
		let (Some(project), Some(store)) = (self.data.world.project(id), &self.store) else {
			return;
		};
		let path = project.path.clone();
		let copies = store.folder().join("copies");
		let origin = project.origin;
		self.work(
			"look at branches",
			move || {
				let found = bases(&path, &copies)?;
				Ok(match origin {
					Origin::Own => found,
					// The only one that is brought again before each task.
					Origin::Others => Bases {
						default: found.default,
						..Bases::default()
					},
				})
			},
			move |state, found| state.tell(Update::Bases(id, found)),
		);
	}

	pub(crate) fn begin_git(&self, id: ProjectId) {
		let Some(project) = self.data.world.project(id) else {
			return;
		};
		let path = project.path.clone();
		self.work(
			"begin with git",
			move || git::begin(&path),
			move |state, done| match done {
				Ok(()) => {
					state.look_at_bases(id);
					state.start_without_git(id);
				}
				Err(error) => state.tell(Update::Failed(Failure::Git(error))),
			},
		);
	}

	/// Only an agent at work says which models it has, and a task of another day can choose one.
	pub(crate) fn keep_models(&self, agent: Agent, models: &[Model]) {
		let kept = (self.store.as_ref()).map(|store| store.keep_agent_models(agent, models));
		if let Some(Err(error)) = kept {
			self.tell(Update::Failed(error.into()));
		}
	}

	/// Looks for the agents of this computer that Astreo can work with.
	pub(crate) fn find_agents(&self) {
		if self.store.is_none() {
			self.tell(Update::Available(self.data.available.clone()));
			return;
		}
		let known = (self.store.as_ref())
			.and_then(|store| store.agent_models().ok())
			.unwrap_or_default();
		self.work(
			"find agents",
			move || {
				[Agent::Claude, Agent::Codex]
					.into_iter()
					.filter_map(|agent| crate::agent::find(agent).ok())
					.map(|found| Available {
						agent: found.agent,
						models: (known.iter())
							.find(|(agent, _)| *agent == found.agent)
							.map(|(_, models)| models.clone())
							.unwrap_or_default(),
					})
					.collect::<Vec<_>>()
			},
			|state, found| state.tell(Update::Available(found.into())),
		);
	}

	/// Keeps what the person is writing for a project and has not sent.
	pub(crate) fn set_draft(&mut self, project: ProjectId, text: &Written) {
		let parts = (text.has_brought())
			.then(|| serde_json::to_string(text).ok())
			.flatten();
		self.keep(|db| {
			if text.is_empty() {
				db.execute("DELETE FROM drafts WHERE project = ?1", [project.0])
			} else {
				db.prepare_cached(
					"INSERT OR REPLACE INTO drafts (project, text, parts)
					SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
				)?
				.execute(params![project.0, text.plain(), parts])
			}
		});
	}

	pub(crate) fn set_task_draft(&self, task: TaskId, draft: &TaskDraft) {
		let text = serde_json::to_string(draft).expect("a draft is plain data");
		self.keep(|db| {
			if draft.is_empty() {
				db.execute(
					"DELETE FROM task_drafts WHERE task = ?1 AND kind = ?2",
					params![task.0, draft.kind()],
				)
			} else {
				db.prepare_cached(
					"INSERT OR REPLACE INTO task_drafts (task, kind, draft)
					SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)",
				)?
				.execute(params![task.0, draft.kind(), text])
			}
		});
	}

	pub(crate) fn tell_drafts(&self) {
		let Some(store) = &self.store else {
			return;
		};
		let of_tasks = (|| -> rusqlite::Result<Vec<(TaskId, TaskDraft)>> {
			let db = store.db();
			let mut read = db.prepare("SELECT task, draft FROM task_drafts")?;
			let rows = read.query_map([], |row| Ok((TaskId(row.get(0)?), row.get(1)?)))?;
			let drafts = rows.filter_map(|row: rusqlite::Result<(TaskId, String)>| match row {
				Ok((task, draft)) => Some(Ok((task, serde_json::from_str(&draft).ok()?))),
				Err(error) => Some(Err(error)),
			});
			drafts.collect()
		})();
		match of_tasks {
			Ok(drafts) => self.tell(Update::TaskDrafts(drafts)),
			Err(error) => self.tell(Update::Failed(Failure::Store(error.into()))),
		}
		let drafts = (|| -> rusqlite::Result<Vec<(ProjectId, Written)>> {
			store
				.db()
				.prepare("SELECT project, text, parts FROM drafts")?
				.query_map([], |row| {
					let (text, parts): (String, Option<String>) = (row.get(1)?, row.get(2)?);
					let parts = parts.and_then(|parts| serde_json::from_str(&parts).ok());
					Ok((ProjectId(row.get(0)?), parts.unwrap_or_else(|| text.into())))
				})?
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Available {
	pub agent: Agent,
	/// The best one first, as it was the last time it worked. Empty until then.
	pub models: Arc<[Model]>,
}

/// Nobody looks for an older one in a menu.
const MOST_BRANCHES: usize = 50;

fn bases(project: &Path, copies: &Path) -> Result<Bases, GitError> {
	let repository = Repository::open(project, copies)?;
	let default = repository.branch_of(Start::DefaultBranch)?;
	let checked_out = repository
		.branch_of(Start::CheckedOut)?
		.filter(|branch| Some(branch) != default.as_ref());
	let mut others = repository.branches()?;
	others.retain(|branch| ![&default, &checked_out].contains(&&Some(branch.clone())));
	others.truncate(MOST_BRANCHES);
	Ok(Bases {
		default,
		checked_out,
		others,
	})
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
