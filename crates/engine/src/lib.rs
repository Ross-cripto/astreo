//! What Astreo knows and does, without a window.
//!
//! [`Engine::start`] opens a thread that is the only one that changes anything. The window sends it
//! [`Command`]s and gets back [`Update`]s: whole pictures of what there is now, which never change
//! once they are sent. Nothing here knows about the window, so the same engine can work behind a
//! window, a phone or a test.

pub mod audit;
mod changes;
mod code;
mod conversation;
mod engine;
mod ids;
pub mod limits;
pub mod plan;
#[cfg(feature = "sample")]
pub mod sample;
mod world;

pub use changes::{Changes, FileChange, LineChange, Row, RowLine};
pub use code::{CodeText, Span, Token};
pub use conversation::{
	CodeLine, Context, Conversation, Entry, Outcome, PlanStep, Preview, Question, Ready, Step, Work,
};
pub use engine::{Command, Data, Engine, Update};
pub use ids::{BotId, ProjectId, QuestionId, TaskId};
pub use world::{
	Agent, Bot, BotShape, BotState, Drawing, Look, Need, Origin, Project, Task, TaskState, World,
};
