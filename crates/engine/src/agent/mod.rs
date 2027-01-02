//! Working with the agent the person already has, Claude Code or Codex, with their own sign-in.
//!
//! [`find`] says what is installed, [`prepare`] brings the program that makes it speak the Agent
//! Client Protocol, and [`Session::open`] starts it and turns what it says into a [`Live`]
//! picture each time something changes. The session lives in a thread of its own.

mod account;
mod adapter;
mod ask;
mod attachment;
mod call;
mod codex;
mod find;
mod hosts;
mod judge;
mod lines;
mod link;
mod live;
mod outcome;
mod quota;
mod session;
mod settings;
mod story;
#[cfg(test)]
mod tests;
mod trouble;

pub use account::Account;
pub(crate) use account::wait;
pub use adapter::{Adapter, AdapterError, prepare};
pub use attachment::{Attachment, AttachmentError};
pub use find::{FindError, Installed, SignIn, find};
pub(crate) use find::{ask, is_there, person_path, places};
pub use hosts::{Hosts, Known};
pub(crate) use hosts::{LONGEST_WHY, Wish};
pub use judge::{Action, Judge, Ruling};
pub use live::{
	Ask, AskKind, Choice, Doing, Failing, Live, Mode, Model, Now, Ran, Spent, Start, Told, Unsent,
};
pub(crate) use quota::{HOURS, WEEK};
pub use quota::{Quota, Window};
pub use session::Session;
pub use trouble::Trouble;
