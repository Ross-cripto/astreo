use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{HandIn, Run};
use crate::{
	Preview,
	limits::{GuardrailId, Hit, Name},
};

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
	/// The program of a guardrail looked at the result.
	Looked(Arc<Looked>),
}

/// What the program of a guardrail said, with the name that the guardrail had then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Looked {
	pub guardrail: GuardrailId,
	pub name: Name,
	/// Its line is the name of the file.
	pub run: Arc<Run>,
	/// What tells its program from another. Nothing for one of before this was noted.
	#[serde(default)]
	pub program: Option<String>,
	/// The guardrail looks with another program now.
	#[serde(default)]
	pub outdated: bool,
}

impl Looked {
	pub fn is_good(&self) -> bool {
		self.run.exit == Some(0)
	}

	/// The last thing it said, which is where a program says how it went.
	pub fn said(&self) -> Option<&str> {
		let lines = self.run.output.lines().map(str::trim);
		lines.filter(|line| !line.is_empty()).next_back()
	}
}

impl Looked {
	/// What the agent has to know to do something about it.
	pub(crate) fn for_agent(&self) -> String {
		let name = match &self.name {
			Name::Own(name) => name.as_str(),
			Name::Starting(_) => self.run.line.as_str(),
		};
		if self.is_good() || self.outdated {
			let what = if self.outdated {
				"its program"
			} else {
				"the code"
			};
			return format!(
				"- «{name}» was looked at, but {what} changed after it. It is looked at again when you end."
			);
		}
		let how = match self.run.exit {
			Some(code) => format!("ended with {code}"),
			None => "did not get to its end".into(),
		};
		let said: Vec<&str> = self.run.output.lines().collect();
		// The whole of it is in the audit for the person.
		let said = said[said.len().saturating_sub(FOR_AGENT)..].join("\n");
		format!(
			"- «{name}» does not hold. `{}` {how}:\n\n```\n{said}\n```",
			self.run.line
		)
	}
}

/// How many of the last lines of a program its agent gets.
const FOR_AGENT: usize = 120;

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
	/// The tools write it while they run: lock files, snapshots of tests.
	Written,
	Test,
	Code,
}

impl Role {
	pub fn of(path: &str) -> Self {
		let whole = path.rsplit('/').next().unwrap_or_default();
		let name = whole.to_lowercase();
		let (stem, end) = name.rsplit_once('.').unwrap_or((&name, ""));
		if matches!(end, "lock" | "lockb" | "snap" | "tsbuildinfo")
			|| matches!(
				name.as_str(),
				"package-lock.json" | "pnpm-lock.yaml" | "go.sum" | "next-env.d.ts"
			) {
			return Self::Written;
		}
		let test = path.split(['/', '.', '_', '-']).any(|part| {
			matches!(
				part.to_lowercase().as_str(),
				"test" | "tests" | "spec" | "specs" | "e2e" | "fixtures" | "stories"
			)
		});
		// `RecetaTest.php`, and not `latest.ts`.
		if test || whole.contains("Test.") || whole.contains("Tests.") {
			return Self::Test;
		}
		let about = ["license", "changelog", "authors", "notice", "readme"].contains(&stem)
			&& matches!(end, "" | "txt");
		if about || matches!(end, "md" | "markdown" | "rst" | "adoc") {
			Self::Prose
		} else {
			Self::Code
		}
	}
}

impl Facts {
	/// Gives the facts that it takes the place of.
	pub fn add(&mut self, at: SystemTime, what: What) -> Vec<Fact> {
		// Only the last time matters of what is done over and over, or a long task would keep a hundred
		// outputs of the same tests.
		let old = self
			.log
			.extract_if(.., |fact| match (&fact.what, &what) {
				(What::Ran(old), What::Ran(new)) => {
					old.line == new.line && old.folder == new.folder
				}
				(What::Edited { path: old }, What::Edited { path: new }) => old == new,
				(What::Opened(old), What::Opened(new)) => old.name == new.name,
				(What::Looked(old), What::Looked(new)) => old.guardrail == new.guardrail,
				_ => false,
			})
			.collect();
		self.log.push(Fact { at, what });
		old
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
		let last = |is: fn(&What) -> bool| {
			self.log
				.iter()
				.filter(|fact| is(&fact.what))
				.map(|fact| fact.at)
				.max()
		};
		let edit =
			last(|what| matches!(what, What::Edited { path } if Role::of(path) != Role::Written));
		let told = last(|what| matches!(what, What::HandedIn(_)));
		edit.is_some_and(|edit| told.is_none_or(|told| edit > told))
	}
}
