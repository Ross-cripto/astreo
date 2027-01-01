//! Who made each commit, and what the engine can tell of it.

use std::{collections::HashMap, path::Path, sync::Arc};

use super::{Author, FileBlame, Signed, Written, place::Place};
use crate::{
	Agent, TaskId,
	project::{
		Commit, Error, blame,
		cli::{git, git_told},
	},
};

/// A task longer than this is not looked at whole: only its last commits are known as its own.
const MOST_OF_TASK: &str = "--max-count=2000";

/// A task that is open in the project, and the branch it works on.
#[derive(Clone, Debug)]
pub(super) struct Worker {
	pub(super) task: TaskId,
	pub(super) title: String,
	pub(super) agent: Agent,
	pub(super) branch: String,
}

/// What it takes to say who made a commit.
#[derive(Debug, Default)]
pub(super) struct Authors {
	/// The email the person signs with, in lowercase.
	person: Option<String>,
	workers: Vec<Worker>,
	/// Which worker made each commit that is only in the branch of its task.
	made: HashMap<String, usize>,
}

impl Authors {
	pub(super) fn find(place: &Place, workers: Vec<Worker>) -> Self {
		let email = git(&place.folder, &["config", "--get", "user.email"]).unwrap_or_default();
		let email = String::from_utf8_lossy(&email).trim().to_lowercase();
		let mut made = HashMap::new();
		for (at, worker) in workers.iter().enumerate() {
			let branch = format!("refs/heads/{}", worker.branch);
			let mut args = vec!["rev-list", MOST_OF_TASK, &branch];
			if let Some(main) = &place.main {
				args.extend(["--not", main]);
			} else {
				// Without a main branch, nothing tells its commits from those before it.
				continue;
			}
			// A task without its branch has no commits of its own.
			let own = git(&place.folder, &args).unwrap_or_default();
			for id in String::from_utf8_lossy(&own).lines() {
				made.entry(id.to_owned()).or_insert(at);
			}
		}
		Self {
			person: Some(email).filter(|email| !email.is_empty()),
			workers,
			made,
		}
	}

	pub(super) fn of(&self, commit: &str, name: &str, email: &str, body: &str) -> Author {
		let worker = self.made.get(commit).map(|at| &self.workers[*at]);
		let email = email.to_lowercase();
		Author {
			name: name.to_owned(),
			is_person: self.person.as_ref() == Some(&email),
			agent: worker
				.map(|worker| worker.agent)
				.or_else(|| agent_of(&email))
				.or_else(|| signed_by(body)),
			task: worker.map(|worker| (worker.task, worker.title.clone())),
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
