//! What Astreo knows and does, without a window.
//!
//! [`Engine::start`] opens a thread that is the only one that changes anything. The window sends it
//! [`Command`]s and gets back [`Update`]s: whole pictures of what there is now, which never change
//! once they are sent. Nothing here knows about the window, so the same engine can work behind a
//! window, a phone or a test.

pub mod agent;
mod agents;
pub mod audit;
mod background;
mod board;
pub mod bots;
pub mod browse;
pub mod browser;
mod changes;
mod clients;
#[cfg(test)]
mod colours_tests;
mod computer;
mod conversation;
mod desk;
mod engine;
pub mod example;
mod failure;
pub mod forge;
mod git;
mod harnesses;
mod idle;
mod ids;
mod keys;
pub mod limits;
pub mod link;
mod minds;
#[cfg(test)]
mod needs;
mod notices;
pub mod others;
mod permissions;
mod place;
pub mod plan;
mod previews;
pub mod project;
mod pulls;
pub mod reach;
pub mod release;
mod review;
mod roles;
#[cfg(feature = "sample")]
pub mod sample;
pub mod sandbox;
mod start;
mod store;
#[cfg(test)]
mod testing;
use astreo_syntax as syntax;
mod tasks;
pub mod terminal;
pub mod tools;
mod unseen;
mod untrusted;
mod usage;
pub mod web;
mod welcome;
mod whole;
mod world;

pub use agents::{
	AgentRequest, Agents, Concern, Escaped, Face, Finding, FindingStatus, Found, Included,
	Installed, Listing, Machine, Manual, NewAgent, Section, Side, Source, Specialist, SpecialistId,
	Spotlight, Title, ToTry, Touch, Trial, TrialRow, Trying, Untried, When, Witness, compare,
	read_own_agents, see_own_agents,
};
pub use astreo_syntax::{CodeText, Span, Token};
pub use background::{Background, PhotoFailure};
pub use board::{
	Asked, Board, BoardCommand, BoardData, BotTask, Card, Changed, ClosedTask, LastRun, Places,
	SideBySide, TasksAtOnce, places,
};
pub use changes::{Changes, Fate, FileChange, LineChange, Numbers, Row, RowLine, Unshown};
pub use computer::{
	Account, Computer, ComputerFailure, Copies, Device, DeviceId, DeviceKind, Load, ModelChoice,
	Other, Program, ProgramTrouble, Service, Share, Signing, WITHOUT_WINDOW,
};
pub use computer::{BY_ITSELF, set_up_service};
pub use conversation::{
	Called, CodeLine, Context, Conversation, Entry, NotLooked, Outcome, PlanStep, Preview,
	Question, Reaching, Ready, Said, Step, Work,
};
pub use desk::{Desk, Halt, Visiting};
pub use engine::{Command, Data, Engine, Update};
pub use failure::Failure;
pub use git::{BranchState, GitError, Repository, Start, Ticks, Unsaid, Watching, WorkCopy};
pub use harnesses::{Damaged, HarnessFailure, Harnesses, Softer};
pub use ids::{BotId, JobId, LineId, NoteId, ProjectId, QuestionId, TaskId};
pub use keys::{
	AskedKey, Key, KeyCommand, KeyFailure, Keys, Secret, StorageFailure, key_host, key_hosts,
	key_name, key_value,
};
pub use minds::Minds;
pub use notices::{
	About, Alert, Channel, Channels, Inbox, Missed, Notice, NoticeCommand, Notices, Quiet, Say,
	Stuck, TimeOfDay,
};
pub use permissions::{OwnPermissions, Permissions};
pub use place::Place;
pub use pulls::{Offer, Opened, Pull, PullCommand, PullStep, Trouble, Waits};
pub use reach::{Brought, Part, Reach, Reached, Written};
pub use review::{
	Columns, Exchange, Note, NoteLine, NoteSent, Review, ReviewCommand, ReviewData, Sent, Standing,
};
pub use roles::{Duty, Effort, Role, Roles};
pub use start::{Available, Bases, TaskDraft};
pub use store::{
	Appearance, Language, Motion, Opens, ProjectFailure, Settings, StoreError, default_database,
};
pub use syntax::color;
pub use unseen::hides_or_joins;
pub use usage::{
	AccountUse, Cap, Caps, DayTokens, Mark, RecentTask, Spender, SpenderTokens, Spending, Usage,
	WeekCaps, add_up, runs_out,
};
pub use welcome::{Welcome, Writer, WriterState};
pub use whole::{Readers, replace};
pub use world::{
	Agent, Bot, BotShape, BotState, Drawing, Look, Need, Origin, Project, Task, TaskState, World,
};
