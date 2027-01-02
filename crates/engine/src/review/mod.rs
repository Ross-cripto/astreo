//! What the person does with the work of an agent: reading it, writing on its lines, asking for what
//! nobody checked and saying yes to its plan.
//!
//! What starts a task hands in here what it finds out, with [`State::set_changes`],
//! [`State::add_fact`] and [`State::set_plan`]. All that the person sends from here to the agent goes
//! through `State::say`.
//!
//! [`State::set_changes`]: crate::engine::State::set_changes
//! [`State::add_fact`]: crate::engine::State::add_fact
//! [`State::set_plan`]: crate::engine::State::set_plan

mod answers;
mod columns;
mod message;
mod note;
pub(crate) mod records;
mod state;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, path::Path, sync::Arc};

use serde::{Deserialize, Serialize};

pub(crate) use answers::FILE as ANSWERS_FILE;
pub use columns::Columns;
pub use note::{Exchange, Note, NoteLine, Standing};

use crate::{
	NoteId,
	audit::{Audit, Facts},
	plan::Plan,
};

/// What there is to review in a task, besides its [`Changes`](crate::Changes).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
	/// From the first written to the last.
	pub notes: Vec<Arc<Note>>,
	/// None while nothing has happened in the task.
	pub audit: Option<Arc<Audit>>,
	pub plan: Option<Arc<Plan>>,
	/// What the person sent from here, by the words that its agent got and the conversation keeps.
	pub sent: Arc<HashMap<String, Sent>>,
	/// Where the task works, while Astreo looks at it: then the lines behind a fold can be brought.
	pub copy: Option<Arc<Path>>,
}

/// What the engine keeps of a task to make its [`Review`].
#[derive(Clone, Debug, Default)]
pub struct ReviewData {
	pub notes: Vec<Arc<Note>>,
	/// The highest number given to a note, also to one that was removed.
	pub last_note: i64,
	pub facts: Facts,
	pub plan: Option<Arc<Plan>>,
	pub sent: Arc<HashMap<String, Sent>>,
}

/// What the person does in the review of a task.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ReviewCommand {
	/// Show what is behind the fold that starts at this line of the file as it is now.
	OpenFold {
		path: String,
		line: u32,
	},
	/// Keep a note until it is sent. The engine gives it its id.
	AddNote(Note),
	/// Say something else in a note. One that was sent waits to be sent again.
	ChangeNote {
		note: NoteId,
		text: String,
	},
	RemoveNote(NoteId),
	/// Send the agent every note it does not have.
	SendNotes,
	/// Ask the agent to check something of «not checked», or all of it with nothing.
	Check(Option<String>),
	/// Say yes to a version of the plan. If there is another by now, nothing happens.
	ApprovePlan {
		version: u32,
	},
	LeavePlan {
		version: u32,
	},
	/// Ask for something else in the plan, or in one of its parts.
	CommentPlan {
		version: u32,
		part: Option<usize>,
		text: String,
	},
}

/// What the person sent to the agent from the review, as the person reads it. What the agent gets
/// says more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
	Notes(Vec<NoteSent>),
	/// The things to check, in a few words. Empty when it is the whole change.
	Check(Vec<String>),
	Approved,
	/// Something else in the plan, and the part it is about.
	Comment {
		part: Option<String>,
		text: String,
	},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSent {
	pub path: String,
	/// The first line and the last.
	pub lines: (u32, u32),
	pub text: String,
}
