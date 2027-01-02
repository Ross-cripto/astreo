//! One host more for an agent to get into, which the person gives or not.
//!
//! Who asks may have read something put there to fool it. So what is shown is the name that would
//! open, its reason is shown as words of its own, and only one of the answers that were offered is
//! a yes.

use std::{fmt, time::Instant};

use serde_json::{Value, json};

use super::{
	ask::{Permission, Shown},
	live::Choice,
};
use crate::{
	Reaching,
	limits::Hit,
	sandbox::HostRule,
	tools::{Answer, Reply},
};

/// Who knows what is open for an agent, and opens what the person gives it.
///
/// It answers in the thread of the session, and the agent waits for it.
pub trait Hosts: Send + Sync {
	fn look(&self, host: &HostRule) -> Known;

	/// Does what the person said. An error is why it is not open, for the agent.
	fn decide(&self, host: &HostRule, choice: Choice) -> Result<(), String>;
}

impl fmt::Debug for dyn Hosts {
	fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
		to.write_str("Hosts")
	}
}

/// What is known of a host before the person says anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
	Open,
	/// It will not open, and why, for the agent.
	Against(String),
	Ask {
		/// The yes can be for the whole project.
		always: bool,
		/// The limit of the person that wants to be asked.
		limit: Option<Hit>,
	},
}

/// Of the reason of an agent, or of the address of a page that it wants to read.
pub(crate) const LONGEST_WHY: usize = 160;

/// What an agent asks for with its tool.
#[derive(Debug)]
pub(crate) struct Wish {
	pub host: HostRule,
	/// In one line and with nothing hidden.
	pub why: String,
	pub answer: Answer,
}

/// A host that the person is asked for.
pub(super) struct Host {
	pub rule: HostRule,
	why: String,
	always: bool,
	pub waits: Vec<Waits>,
}

/// Who waits to know whether it opens.
pub(super) enum Waits {
	/// It asked for it with the tool.
	Tool { answer: Answer, until: Instant },
	/// It was about to go there. `request` is the message to answer.
	Call {
		request: Value,
		permission: Box<Permission>,
	},
}

impl Host {
	pub fn new(rule: HostRule, why: String, always: bool, waits: Waits) -> Self {
		Self {
			rule,
			why,
			always,
			waits: vec![waits],
		}
	}

	fn options(&self) -> Vec<(&'static str, Choice)> {
		let always = self.always.then_some((Reaching::ALWAYS, Choice::YesAlways));
		let (yes, no) = ((Reaching::YES, Choice::Yes), (Reaching::NO, Choice::No));
		[Some(yes), always, Some(no)]
			.into_iter()
			.flatten()
			.collect()
	}

	pub fn shown(&self) -> Shown {
		let (labels, choices) = self.options().into_iter().unzip::<_, _, Vec<_>, Vec<_>>();
		let host = self.rule.name().to_owned();
		Shown {
			text: format!("Wants to get into {host}\n{}", self.why),
			options: labels.into_iter().map(str::to_owned).collect(),
			details: Vec::new(),
			several: false,
			choices: Some(choices),
			reaching: Some(Reaching {
				host,
				why: self.why.clone(),
			}),
		}
	}

	/// What an answer is: a no when it is none of the options. Nothing when nothing was said.
	pub fn read(&self, said: &str) -> Option<Choice> {
		if said.trim().is_empty() {
			return None;
		}
		let chosen = self.options().into_iter().find(|(label, _)| *label == said);
		Some(chosen.map_or(Choice::No, |(_, choice)| choice))
	}

	/// Whether a call of its tool still waits, which one can do with its turn over.
	pub fn is_wanted_by_tool(&self) -> bool {
		let mut waits = self.waits.iter();
		waits.any(|wait| matches!(wait, Waits::Tool { .. }) && wait.is_wanted())
	}

	pub fn leave_unwanted(&mut self) {
		let nobody = self.reply(None);
		for wait in self.waits.extract_if(.., |wait| !wait.is_wanted()) {
			if let Waits::Tool { answer, .. } = wait {
				answer.say_apart(nobody.clone());
			}
		}
	}

	pub fn is_of(&self, request: &Value) -> bool {
		self.waits.iter().any(|wait| wait.is_of(request))
	}

	/// What its tool says. Nothing when there was no answer.
	pub fn reply(&self, outcome: Option<&Result<(), String>>) -> Reply {
		match outcome {
			Some(Ok(())) => Reply::text(format!("{} is open now. Try again.", self.rule.name())),
			Some(Err(why)) => Reply::failed(why),
			None => Reply::failed("There was no answer, and nothing was opened. Go on without it."),
		}
	}
}

impl Waits {
	pub fn is_wanted(&self) -> bool {
		match self {
			Self::Tool { answer, until } => Instant::now() < *until && answer.is_wanted(),
			Self::Call { .. } => true,
		}
	}

	pub fn is_of(&self, asked: &Value) -> bool {
		matches!(self, Self::Call { request, .. } if request == asked)
	}
}

/// The answer to a call that nobody will say yes or no to.
pub(super) fn cancelled() -> Value {
	json!({ "outcome": { "outcome": "cancelled" } })
}
