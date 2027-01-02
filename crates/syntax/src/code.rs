use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// One line of code and what each of its pieces is. What no span covers is plain text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeText {
	pub text: Arc<str>,
	/// In order, without overlaps, in bytes of `text`.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
	pub start: u32,
	pub end: u32,
	pub token: Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Token {
	Attribute,
	Punctuation,
	Comment,
	Keyword,
	Function,
	Type,
	String,
	Number,
}
