//! Who made each commit, and what the engine can tell of it.

use std::{
	collections::{HashMap, HashSet},
	path::Path,
	sync::Arc,
};

use super::{
	Author, FileBlame, Signed, Written,
	kept::{self, Found, Kept},
	place::Place,
};
use crate::{
	Agent, TaskId,
	project::{
		Commit, Error, blame,
		cli::{git, git_told},
	},
};

/// A task that is open in the project, and the branch it works on.
#[derive(Clone, Debug)]
pub(super) struct Worker {
	pub(super) task: TaskId,
	pub(super) title: String,
	pub(super) agent: Agent,
	pub(super) branch: String,
	/// The commit it began at.
	pub(super) base: Option<String>,
}

/// A task that some commit is of.
#[derive(Debug)]
struct Of {
	task: TaskId,
	title: String,
	agent: Agent,
}

/// What it takes to say who made a commit.
#[derive(Debug, Default)]
pub(super) struct Authors {
	/// The email the person signs with, in lowercase.
	person: Option<String>,
	tasks: Vec<Of>,
	/// Which of them made each commit.
	made: HashMap<String, usize>,
}

impl Authors {
	/// `kept` is what was known of the commits of the tasks. What git tells now and was not there is
	/// given back, to be kept.
	pub(super) fn find(place: &Place, workers: Vec<Worker>, kept: Vec<Kept>) -> (Self, Found) {
		let email = git(&place.folder, &["config", "--get", "user.email"]).unwrap_or_default();
		let email = String::from_utf8_lossy(&email).trim().to_lowercase();
		let mut authors = Self {
			person: Some(email).filter(|email| !email.is_empty()),
			..Self::default()
		};
		let mut found = Found::default();
		let mut known = HashSet::new();
		for one in &kept {
			known.insert((one.task, one.commit.as_str()));
			authors.note(&one.commit, one.task, &one.title, one.agent);
		}
		// Without a main branch, nothing tells the commits of a task from those before it.
		if let Some(main) = &place.main {
			for worker in &workers {
				let base = worker.base.as_deref();
				for noted in kept::own(&place.folder, &worker.branch, main, base) {
					authors.note(&noted.commit, worker.task, &worker.title, worker.agent);
					found.add(&known, worker.task, noted);
				}
			}
		}
		for merged in kept.iter().filter(|one| one.merged) {
			let of_kept = kept
				.iter()
				.filter(|one| one.task == merged.task)
				.filter_map(|one| one.stamp.as_deref());
			let of_found = found
				.iter()
				.filter(|(task, _)| *task == merged.task)
				.map(|(_, noted)| noted.stamp.as_str());
			let stamps: Vec<&str> = of_kept.chain(of_found).collect();
			let landed = kept::landed(&place.folder, &merged.commit, &stamps);
			for noted in landed.into_iter().flatten() {
				authors.note(&noted.commit, merged.task, &merged.title, merged.agent);
				found.add_landed(merged.task, noted);
			}
		}
		(authors, found)
	}

	/// The first task that had it keeps it.
	fn note(&mut self, commit: &str, task: TaskId, title: &str, agent: Agent) {
		if self.made.contains_key(commit) {
			return;
		}
		let at = self.tasks.iter().position(|of| of.task == task);
		let at = at.unwrap_or_else(|| {
			self.tasks.push(Of {
				task,
				title: title.to_owned(),
				agent,
			});
			self.tasks.len() - 1
		});
		self.made.insert(commit.to_owned(), at);
	}

	pub(super) fn of(&self, commit: &str, name: &str, email: &str, body: &str) -> Author {
		let of = self.made.get(commit).map(|at| &self.tasks[*at]);
		let email = email.to_lowercase();
		Author {
			name: name.to_owned(),
			is_person: self.person.as_ref() == Some(&email),
			agent: of
				.map(|of| of.agent)
				.or_else(|| agent_of(&email))
				.or_else(|| signed_by(body)),
			task: of.map(|of| (of.task, of.title.clone())),
		}
	}
}

/// The agents sign at the end of the message as one more author.
fn signed_by(body: &str) -> Option<Agent> {
	body.lines().rev().find_map(|line| {
		let (key, value) = line.split_once(':')?;
		if !key.trim().eq_ignore_ascii_case("co-authored-by") {
			return None;
		}
		let (_, email) = value.rsplit_once('<')?;
		agent_of(&email.trim_end().trim_end_matches('>').to_lowercase())
	})
}

fn agent_of(email: &str) -> Option<Agent> {
	match email {
		"noreply@anthropic.com" => Some(Agent::Claude),
		"noreply@openai.com" | "codex@openai.com" => Some(Agent::Codex),
		"cursoragent@cursor.com" => Some(Agent::Cursor),
		_ => None,
	}
}

pub(super) fn signed(commit: &Arc<Commit>, authors: &Authors) -> Signed {
	Signed {
		by: authors.of(&commit.id, &commit.author, &commit.email, &commit.body),
		commit: commit.clone(),
	}
}

pub(super) fn written(place: &Place, path: &str, authors: &Authors) -> Result<FileBlame, Error> {
	let found = blame(&place.folder, place.commit.as_deref(), path)?;
	let ids = found.commits.iter().map(|commit| commit.id.as_str());
	let bodies = bodies(&place.folder, ids)?;
	let parts = found.commits.iter().map(|commit| {
		let body = bodies.get(&commit.id).map_or("", String::as_str);
		Arc::new(Written {
			by: authors.of(&commit.id, &commit.author, &commit.email, body),
			commit: commit.id.clone(),
			summary: commit.summary.clone(),
			when: commit.when,
		})
	});
	Ok(FileBlame {
		parts: parts.collect(),
		lines: found.lines,
	})
}

/// The messages of some commits without their first line, where the agents sign.
fn bodies<'a>(
	folder: &Path,
	ids: impl Iterator<Item = &'a str>,
) -> Result<HashMap<String, String>, Error> {
	let input: String = ids.flat_map(|id| [id, "\n"]).collect();
	if input.is_empty() {
		return Ok(HashMap::new());
	}
	let said = git_told(
		folder,
		&[
			"log",
			"-z",
			"--no-walk=unsorted",
			"--stdin",
			"--format=%H%n%b",
		],
		Some(input.into_bytes()),
	)?;
	let told = String::from_utf8_lossy(&said);
	let bodies = told.split('\0').filter_map(|commit| {
		let (id, body) = commit.split_once('\n')?;
		Some((id.to_owned(), body.to_owned()))
	});
	Ok(bodies.collect())
}
