//! Agents for one job: a specialist in one thing, such as reviewing, that is called when wanted.
//!
//! Some come with the app. Others are the ones the person already has in Claude Code, Codex or
//! Cursor, read only after they say yes. Using one copies it into Astreo's own database and folder;
//! the original is never written. What those files say is data of others: it is kept and shown as
//! it is, and the tools it names are only what it asks for. And others are made for the person by the
//! bot that comes with Astreo, from what they tell it.

pub(crate) mod catalog;
mod compare;
mod counts;
mod made;
mod parse;
pub(crate) mod proof;
mod read;
mod shelf;
mod types;
mod when;

pub use compare::{Side, compare};
pub(crate) use made::Draft;
pub use made::NewAgent;
pub(crate) use shelf::of_market;
pub use shelf::{AgentRequest, read_own_agents, see_own_agents};
pub use types::*;
pub use when::{Concern, When};
