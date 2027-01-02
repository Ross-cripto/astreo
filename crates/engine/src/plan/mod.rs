//! The plan of a task: asked for only when the change is big or touches something delicate.
//!
//! Nobody can know how big a change will be before it starts, so it is known from two sides. The
//! agent is told when to hand in a plan, in a file with a strict shape. And [`PlanRule::halts`]
//! counts what is really written, and stops the one that goes past without an approved plan.

mod rule;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub use rule::{Delicate, Halt, PlanRule, Reason};
pub(crate) use rule::{pair, words};

use crate::audit::{BadHandIn, short};

const MOST_PARTS: usize = 7;
const MOST_FILES: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
	/// Goes up each time that what it says changes, so that nobody approves what they have not seen.
	pub version: u32,
	pub parts: Vec<Part>,
	/// What stays as it is.
	pub leaves: String,
	/// How it will be checked.
	pub proof: String,
	/// The ones it says it will change.
	pub files: Vec<String>,
	/// What it says it touches, and what its files say.
	pub touches: Vec<Delicate>,
	pub state: PlanState,
	/// What the person asked to change, of this version and of the ones before.
	pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
	pub what: String,
	#[serde(default)]
	pub detail: String,
	#[serde(default)]
	pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
	/// It is small, so it needs no yes.
	Free,
	Waiting,
	/// The person left it for another moment. It can still be approved.
	Later,
	/// The person asked for changes, and the agent has not handed in another.
	Returned,
	Approved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
	/// The version it was written on.
	pub version: u32,
	/// The part it talks about, by its place.
	pub part: Option<usize>,
	pub text: String,
}

/// The person decided about a plan that is not the one there is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandedIn {
	parts: Vec<Part>,
	#[serde(default)]
	leaves: String,
	#[serde(default)]
	proof: String,
	files: Vec<String>,
	#[serde(default)]
	touches: Vec<Delicate>,
}

impl Plan {
	/// Its name in the private folder of the task.
	pub const FILE: &str = "plan.json";

	/// What the agent wrote, after the plan there was before.
	pub fn read(json: &str, before: Option<&Self>, rule: &PlanRule) -> Result<Self, BadHandIn> {
		let wrong = |what: &str| BadHandIn::Wrong(what.into());
		let handed: HandedIn =
			serde_json::from_str(json).map_err(|error| BadHandIn::Wrong(error.to_string()))?;
		if handed.parts.is_empty() || handed.parts.len() > MOST_PARTS {
			return Err(wrong("`parts` needs from 1 to 7 parts"));
		}
		if handed.parts.iter().any(|part| part.what.trim().is_empty()) {
			return Err(wrong("every part needs its `what`"));
		}
		let mut files: Vec<String> = handed
			.files
			.iter()
			.map(|file| file.trim_start_matches("./").to_owned())
			.collect();
		files.sort();
		files.dedup();
		if files.is_empty() || files.len() > MOST_FILES {
			return Err(wrong("`files` needs each file that will change"));
		}
		if files.iter().any(|file| {
			file.is_empty()
				|| file.starts_with(['/', '~'])
				|| file.ends_with('/')
				|| file.contains(['*', '\n'])
				|| file.split('/').any(|part| part == "..")
		}) {
			return Err(wrong(
				"`files` takes files from the project's folder, without `..`, folders or wildcards",
			));
		}
		let mut touches = handed.touches;
		touches.extend(files.iter().flat_map(|file| Delicate::of(file)));
		touches.sort();
		touches.dedup();
		let parts = handed.parts.into_iter().map(|part| Part {
			what: short(&part.what, 70),
			detail: short(&part.detail, 160),
			done: part.done,
		});
		let mut plan = Self {
			version: 1,
			parts: parts.collect(),
			leaves: short(&handed.leaves, 160),
			proof: short(&handed.proof, 160),
			files,
			touches,
			state: PlanState::Free,
			comments: Vec::new(),
		};
		if !plan.reasons(rule).is_empty() {
			plan.state = PlanState::Waiting;
		}
		if let Some(before) = before {
			plan.comments.clone_from(&before.comments);
			if plan.says_the_same(before) {
				plan.version = before.version;
				// What went ahead alone can need a yes now: the person changed what is asked for.
				if before.state != PlanState::Free {
					plan.state = before.state;
				}
			} else {
				plan.version = before.version + 1;
			}
		}
		Ok(plan)
	}

	/// Why it waits for a yes. Empty when it is small.
	pub fn reasons(&self, rule: &PlanRule) -> Vec<Reason> {
		let delicate = self
			.touches
			.iter()
			.filter(|delicate| rule.touches.contains(delicate))
			.map(|delicate| Reason::Touches(*delicate));
		let count = self.files.len();
		let big = rule
			.files
			.is_some_and(|files| count >= files)
			.then_some(Reason::Files(count));
		delicate.chain(big).collect()
	}

	fn says_the_same(&self, other: &Self) -> bool {
		let parts = |plan: &Self| {
			plan.parts
				.iter()
				.map(|part| (part.what.clone(), part.detail.clone()))
				.collect::<Vec<_>>()
		};
		parts(self) == parts(other)
			&& self.files == other.files
			&& self.touches == other.touches
			&& self.leaves == other.leaves
			&& self.proof == other.proof
	}

	/// The person says yes to `version`. What comes back is for the agent.
	pub fn approve(&mut self, version: u32) -> Result<String, Changed> {
		self.decide(version, PlanState::Approved)?;
		Ok("The person approved the plan. Go ahead with it.".into())
	}

	pub fn leave(&mut self, version: u32) -> Result<(), Changed> {
		self.decide(version, PlanState::Later)
	}

	/// The person wants something else. What comes back is for the agent.
	pub fn ask_changes(
		&mut self,
		version: u32,
		part: Option<usize>,
		text: &str,
	) -> Result<String, Changed> {
		self.decide(version, PlanState::Returned)?;
		let about = part
			.and_then(|part| self.parts.get(part))
			.map(|part| format!(" about «{}»", part.what));
		let message = format!(
			"The person asks for changes in the plan{}:\n\n{text}\n\nWrite {} again with them and end your turn. \
			 Do not change anything else yet.",
			about.as_deref().unwrap_or_default(),
			Self::FILE,
		);
		self.comments.push(Comment {
			version,
			part: about.and(part),
			text: text.into(),
		});
		Ok(message)
	}

	fn decide(&mut self, version: u32, state: PlanState) -> Result<(), Changed> {
		if self.version != version {
			return Err(Changed);
		}
		self.state = state;
		Ok(())
	}
}
