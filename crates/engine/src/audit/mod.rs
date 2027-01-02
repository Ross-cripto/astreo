//! The audit of a task: what was asked, what was done, what was checked and what was not.
//!
//! It is made again from the [`Facts`] each time, so it never says something that stopped being true.
//! What ran, what changed and which limits acted are facts that Astreo saw. What only the agent can
//! tell comes in a [`HandIn`], a file with a strict shape, and none of it counts as checked unless a
//! fact proves it.

mod build;
mod check;
mod facts;
mod hand_in;
mod output;
#[cfg(test)]
mod tests;

pub use build::{Acted, Audit, Changed, ChangedFile, Checked, Doubt, Proof, Unchecked};
pub(crate) use check::TAIL;
pub(crate) use check::test_counts;
pub use check::{Check, CheckKind, Count, Run};
pub(crate) use facts::Role;
pub use facts::{Fact, Facts, Looked, Opened, What};
pub(crate) use hand_in::short;
pub use hand_in::{BadHandIn, Claim, FileNote, HandIn, Note, handed_in};
