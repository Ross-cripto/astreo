use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{HandIn, Run};
use crate::{Preview, limits::Hit};

/// What happened in a task that its audit is made from, in order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
	/// The first message of the person.
	pub asked: String,
	/// How long the agent has worked, in seconds.
	pub worked: u64,
	pub log: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fact {
	pub at: SystemTime,
	pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
	Ran(Arc<Run>),
	/// A file of the project was written or deleted, whoever did it. The time is the one of the file.
	Edited {
		path: String,
	},
	Opened(Opened),
	HandedIn(Arc<HandIn>),
	/// The person wants something of «sin comprobar» to be checked. Nothing is all of it.
	AskedToCheck {
		key: Option<String>,
	},
	/// A limit acted. What the person answered, if it asked and there is an answer.
	Limit {
		hit: Hit,
		allowed: Option<bool>,
	},
}

/// A page or a file that was opened and looked at, by a tool whose result we see.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opened {
	/// Its address, or its path from the project's folder.
	pub name: String,
	/// It opened without errors.
	pub good: bool,
	pub previews: Vec<Preview>,
}

/// What a file of a project is for. What was checked before a change is only worth again if the
/// change could not alter it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
	/// Only people read it.
	Prose,
	Test,
	Code,
}

impl Role {
	pub fn of(path: &str) -> Self {
		let name = path.rsplit('/').next().unwrap_or_default().to_lowercase();
		let end = name.rsplit_once('.').map_or("", |(_, end)| end);
		if matches!(end, "md" | "mdx" | "markdown" | "rst" | "adoc" | "txt")
			&& name != "cmakelists.txt"
			|| ["license", "changelog", "authors", "notice", "readme"]
				.iter()
				.any(|start| name.starts_with(start))
		{
			return Self::Prose;
		}
		let parts = path.split(['/', '.', '_', '-']);
		let test = parts.into_iter().any(|part| {
			matches!(
				part.to_lowercase().as_str(),
				"test" | "tests" | "spec" | "specs" | "e2e" | "fixtures" | "snap" | "stories"
			)
		}) || name.split('.').next().is_some_and(|name| {
			// `RecetaTest.php`, before the name was in lower case.
			name.ends_with("test") && path.contains("Test.")
		});
		if test { Self::Test } else { Self::Code }
	}
}

impl Facts {
	pub fn add(&mut self, at: SystemTime, what: What) {
		// Only the last time matters of what is done over and over, or a long task would keep a hundred
		// outputs of the same tests.
		self.log.retain(|fact| match (&fact.what, &what) {
			(What::Ran(old), What::Ran(new)) => old.line != new.line || old.folder != new.folder,
			(What::Edited { path: old }, What::Edited { path: new }) => old != new,
			(What::Opened(old), What::Opened(new)) => old.name != new.name,
			_ => true,
		});
		self.log.push(Fact { at, what });
	}

	/// What the person said to the last time that this limit asked.
	pub fn answer(&mut self, hit: &Hit, yes: bool) {
		let last = self
			.log
			.iter_mut()
			.rev()
			.find_map(|fact| match &mut fact.what {
				What::Limit {
					hit: asked,
					allowed,
				} if asked == hit => Some(allowed),
				_ => None,
			});
		if let Some(allowed) = last {
			*allowed = Some(yes);
		}
	}

	/// The agent changed something after it told what it did, or never told it.
	pub fn is_behind(&self) -> bool {
		let told = self
			.log
			.iter()
			.filter(|fact| matches!(fact.what, What::HandedIn(_)))
			.map(|fact| fact.at)
			.max();
		self.last_edit(&[Role::Prose, Role::Test, Role::Code])
			.is_some_and(|edit| told.is_none_or(|told| edit > told))
	}

	pub(super) fn last_edit(&self, roles: &[Role]) -> Option<SystemTime> {
		self.log
			.iter()
			.filter(|fact| match &fact.what {
				What::Edited { path } => roles.contains(&Role::of(path)),
				_ => false,
			})
			.map(|fact| fact.at)
			.max()
	}
}
