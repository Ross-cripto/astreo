//! The tools that Astreo gives to an agent in its box, for it to do things here.
//!
//! An agent starts by itself the servers of its tools and speaks MCP with them, so what it starts is
//! Astreo again, with one argument and inside the same box. That program knows nothing: it carries
//! bytes between the agent and a socket in the temporary folder of the box, which no other box has
//! ([`relay`]). What a tool does is in this process, where nothing the agent can write is.
//!
//! Who asks is who the socket is of, whatever it says. And what it asks for was written by a model
//! that may have read something put there to fool it, so who answers a [`Call`] looks at it as such.

mod relay;
mod server;
#[cfg(test)]
mod tests;
mod wire;

use std::{path::Path, time::Duration};

pub use relay::{Door, relay};
use serde_json::{Value, json};
pub use server::{Answer, Call, Server};

/// Something that an agent can ask for.
#[derive(Clone, Debug)]
pub struct Tool {
	pub name: &'static str,
	/// What it is for and when to use it, for the model.
	pub about: String,
	/// The JSON Schema of what it takes, which is always an object.
	pub input: Value,
	/// When it is taken for lost.
	pub time: Duration,
}

impl Tool {
	pub fn new(name: &'static str, about: impl Into<String>, input: Value) -> Self {
		Self {
			name,
			about: about.into(),
			input,
			time: Duration::from_secs(60),
		}
	}
}

/// What a tool answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
	content: Vec<Value>,
	failed: bool,
}

/// What fits in an answer. Claude Code leaves out what is much longer, and a model reads none of it
/// well.
const LONGEST: usize = 48_000;

impl Reply {
	pub fn text(text: impl Into<String>) -> Self {
		Self {
			content: vec![json!({ "type": "text", "text": cut(text.into(), LONGEST) })],
			failed: false,
		}
	}

	/// It was not done, and this is why, in words that say what to do next.
	pub fn failed(why: impl Into<String>) -> Self {
		Self {
			failed: true,
			..Self::text(why)
		}
	}

	/// `kind` is its media type, like `image/png`.
	pub fn and_picture(mut self, kind: &str, bytes: &[u8]) -> Self {
		use base64::Engine as _;
		let data = base64::engine::general_purpose::STANDARD.encode(bytes);
		self.content
			.push(json!({ "type": "image", "mimeType": kind, "data": data }));
		self
	}

	pub fn has_failed(&self) -> bool {
		self.failed
	}

	/// All that it says in words.
	pub fn words(&self) -> String {
		let words = self.content.iter().filter_map(|it| it["text"].as_str());
		words.collect::<Vec<_>>().join("\n")
	}
}

/// At most so many bytes of it, and whether there was more.
fn cut(mut text: String, most: usize) -> String {
	if text.len() > most {
		let end = (0..=most).rev().find(|at| text.is_char_boundary(*at));
		text.truncate(end.unwrap_or_default());
		text.push_str("\n[cut here: it is too long to be given whole]");
	}
	text
}

/// How the agents call the tools of this server: `mcp__astreo__` and the name.
pub(crate) const NAME: &str = "astreo";

/// How Claude names the one that runs a command in the other box of a project of others, which is the
/// only one that a [`Judge`](crate::agent::Judge) hears of.
pub(crate) const RUN: &str = "mcp__astreo__run";

/// How long an agent waits for any of them. Each has its own time, counted on this side.
pub(crate) const PATIENCE: Duration = Duration::from_secs(60 * 60);

/// Whether a tool, as Claude names it, is one of these.
pub(crate) fn is_own(name: &str) -> bool {
	name.strip_prefix("mcp__")
		.and_then(|rest| rest.strip_prefix(NAME))
		.is_some_and(|rest| rest.starts_with("__"))
}

/// A folder where a socket fits: systems give its path about a hundred bytes.
pub(crate) fn fits(folder: &Path) -> bool {
	folder.as_os_str().len() < 90
}
