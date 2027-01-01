//! What Astreo knows and does, without a window.
//!
//! [`Engine::start`] opens a thread that is the only one that changes anything. The window sends it
//! [`Command`]s and gets back [`Update`]s: whole pictures of what there is now, which never change
//! once they are sent. Nothing here knows about the window, so the same engine can work behind a
//! window, a phone or a test.

mod changes;
mod code;
mod conversation;
mod engine;
mod git;
mod ids;
#[cfg(feature = "sample")]
pub mod sample;
mod syntax;
mod world;

pub use changes::{Changes, Fate, FileChange, LineChange, Row, RowLine, Unshown};
pub use code::{CodeText, Span, Token};
pub use conversation::{
	CodeLine, Context, Conversation, Entry, Outcome, PlanStep, Preview, Question, Ready, Step, Work,
};
pub use engine::{Command, Data, Engine, Update};
pub use git::{BranchState, GitError, Repository, Start, Ticks, Watching, WorkCopy};
pub use ids::{BotId, ProjectId, QuestionId, TaskId};
pub use syntax::color;
pub use world::{
	Agent, Bot, BotShape, BotState, Drawing, Look, Need, Origin, Project, Task, TaskState, World,
};
