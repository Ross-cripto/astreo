//! What Astreo knows and does, without a window.
//!
//! [`Engine::start`] opens a thread that is the only one that changes anything. The window sends it
//! [`Command`]s and gets back [`Update`]s: whole pictures of what there is now, which never change
//! once they are sent. Nothing here knows about the window, so the same engine can work behind a
//! window, a phone or a test.

pub mod agent;
pub mod audit;
mod changes;
mod code;
mod conversation;
mod engine;
mod failure;
pub mod forge;
mod git;
mod ids;
pub mod project;
pub mod reach;
pub mod limits;
pub mod plan;
#[cfg(feature = "sample")]
pub mod sample;
mod store;
pub mod terminal;
mod syntax;
mod world;

pub use changes::{Changes, Fate, FileChange, LineChange, Row, RowLine, Unshown};
pub use code::{CodeText, Span, Token};
pub use conversation::{
	Called, CodeLine, Context, Conversation, Entry, Outcome, PlanStep, Preview, Question, Ready,
	Said, Step, Work,
};
pub use engine::{Command, Data, Engine, Update};
pub use failure::Failure;
pub use ids::{BotId, ProjectId, QuestionId, TaskId};
pub use store::{Appearance, Language, ProjectFailure, Settings, StoreError, default_database};
pub use reach::{Brought, Part, Reach, Reached, Written};
pub use git::{BranchState, GitError, Repository, Start, Ticks, Watching, WorkCopy};
pub use syntax::color;
pub use world::{
	Agent, Bot, BotShape, BotState, Drawing, Look, Need, Origin, Project, Task, TaskState, World,
};
