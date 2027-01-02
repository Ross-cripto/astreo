//! Working from one computer with the projects and the agents of another.
//!
//! The computer that has the projects goes on running everything. Another one of the person, its
//! *device*, shows the same and asks for the same over a connection between the two, with no server
//! in the middle: TLS in which each knows the key of the other since they were paired. Nothing of a
//! project is kept in the device, and no code runs there.

mod addresses;
mod call;
mod door;
mod identity;
mod page;
mod pair;
#[cfg(test)]
mod tests;
mod tls;
mod wire;

pub use addresses::Listen;
pub use call::{Home, PairFailure};
pub use door::CodeEnd;
pub use identity::Print;
pub use page::Words;
pub use pair::{Code, Invitation};
