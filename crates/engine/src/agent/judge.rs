use std::{fmt, sync::Arc};

use agent_client_protocol_schema::v1::{ToolCallUpdateFields, ToolKind};

use super::live::Mode;
use crate::limits::Attempt;

/// Who decides about each thing that the agent is about to do, before it does it.
///
/// It answers in the thread of the session, and the agent waits for it.
#[derive(Clone)]
pub struct Judge(Arc<dyn Fn(&Action, Mode) -> Ruling + Send + Sync>);

/// Something the agent is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
	Try(Attempt),
	/// Searches the web, which its maker does for it.
	Search(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ruling {
	Go,
	/// The person decides.
	Ask,
	/// It does not happen, and the agent is told why.
	Stop {
		why: String,
	},
}

impl Judge {
	pub fn new(rule: impl Fn(&Action, Mode) -> Ruling + Send + Sync + 'static) -> Self {
		Self(Arc::new(rule))
	}

	/// Nothing when it is not known what the tool does.
	pub(super) fn rule(&self, fields: &ToolCallUpdateFields, mode: Mode) -> Option<Ruling> {
		Action::read(fields).map(|action| (self.0)(&action, mode))
	}
}

impl fmt::Debug for Judge {
	fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
		to.write_str("Judge")
	}
}

impl Action {
	fn read(fields: &ToolCallUpdateFields) -> Option<Self> {
		let input = fields.raw_input.as_ref()?;
		let word = |key: &str| input[key].as_str().map(str::to_owned);
		if let Some(line) = word("command") {
			return Some(Self::Try(Attempt::Run(line)));
		}
		if let Some(file) = word("file_path").or_else(|| word("notebook_path")) {
			let changes = ["content", "old_string", "new_string", "new_source", "edits"];
			let writes = changes.iter().any(|key| !input[key].is_null())
				|| !matches!(fields.kind, None | Some(ToolKind::Read));
			return Some(Self::Try(if writes {
				Attempt::Write(file)
			} else {
				Attempt::Read(file)
			}));
		}
		if let Some(url) = word("url") {
			return Some(Self::Try(Attempt::Reach { url, sends: false }));
		}
		word("query").map(Self::Search)
	}
}
