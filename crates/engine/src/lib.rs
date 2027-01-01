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
mod computer;
mod conversation;
mod engine;
mod failure;
pub mod forge;
mod git;
mod ids;
<<<<<<< HEAD
mod notices;
mod place;
=======
pub mod limits;
pub mod plan;
>>>>>>> main
pub mod project;
mod roles;
#[cfg(feature = "sample")]
pub mod sample;
mod store;
mod syntax;
pub mod terminal;
<<<<<<< HEAD
mod tidy;
=======
>>>>>>> main
mod world;

pub use changes::{Changes, Fate, FileChange, LineChange, Row, RowLine, Unshown};
pub use code::{CodeText, Span, Token};
pub use computer::{
	Account, Computer, ComputerFailure, Copies, Device, DeviceId, DeviceKind, Load, ModelChoice,
	Other, Program, ProgramTrouble, Service, Share, Signing,
};
pub use conversation::{
	CodeLine, Context, Conversation, Entry, Outcome, PlanStep, Preview, Question, Ready, Step, Work,
};
pub use engine::{Command, Data, Engine, Update};
pub use failure::Failure;
pub use git::{BranchState, GitError, Repository, Start, Ticks, Watching, WorkCopy};
pub use ids::{BotId, ProjectId, QuestionId, TaskId};
<<<<<<< HEAD
pub use notices::{Channel, Channels, Notice, Notices, Quiet, TimeOfDay};
pub use place::Place;
pub use roles::{Effort, Role, Roles};
pub use store::{
	Appearance, Language, Motion, Opens, ProjectFailure, Settings, StoreError, default_database,
};
=======
pub use store::{Appearance, Language, ProjectFailure, Settings, StoreError, default_database};
>>>>>>> main
pub use syntax::color;
pub use world::{
	Agent, Bot, BotShape, BotState, Drawing, Look, Need, Origin, Project, Task, TaskState, World,
};
