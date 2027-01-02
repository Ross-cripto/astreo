//! Working from one computer with the projects and the agents of another.
//!
//! The computer that has the projects goes on running everything. Another one of the person, its
//! *device*, shows the same and asks for the same over a connection between the two, with no server
//! in the middle: TLS in which each knows the key of the other since they were paired. Nothing of a
//! project is kept in the device, and no code runs there.

mod addresses;
mod asked;
mod call;
mod door;
mod far;
mod folders;
mod identity;
pub(crate) mod kind;
mod page;
mod pair;
mod remote;
mod screens;
mod state;
mod talk;
#[cfg(test)]
mod tests;
mod tls;
#[cfg(test)]
mod travels;
#[cfg(test)]
mod trip;
mod visit;
mod windows;
mod wire;

use serde::{Deserialize, Serialize};

pub use addresses::Listen;
pub use asked::NotArrived;
pub(crate) use asked::Once;
pub use call::{Home, PairFailure, join};
pub use door::CodeEnd;
pub use folders::{Folder, Folders};
pub use identity::Print;
pub use page::Words;
pub use pair::{Code, Invitation};
pub(crate) use state::Links;
pub use state::{LinkCommand, Linking, Waiting, Way};
pub use windows::{ask_in_terminal, wait_to_be_stopped};

/// The computer that has the projects, for a device of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct There {
	pub name: String,
	pub connection: Connection,
	/// It is this same computer, where the engine runs without a window.
	pub here: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
	On,
	/// It doesn't answer. It is tried again until it does.
	Away,
	/// Somebody answers there and hangs up: it is another computer, or this one is not a device of it
	/// any more.
	NotLetIn,
	/// The person took this one out. It works with its own projects the next time it starts.
	TakenOut,
	/// They don't understand each other until Astreo is updated in this one, or in the other.
	UpdateThis,
	UpdateThat,
}
