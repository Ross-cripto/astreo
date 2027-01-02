//! What an agent can't do, whatever it is told: rules in code over what it is about to do.
//!
//! A [`Guardrail`] is what a person reads («Nada sale del PC sin tu sí»), and its [`Limit`]s are
//! what makes it hold. [`Harness::judge`] reads an [`Attempt`] and gives a [`Verdict`]. What can't be
//! understood is taken as the worst it could be.
//!
//! These are decisions inside a box and not the wall: a program that the agent runs can do things
//! that its command line does not say.

mod guardrail;
mod harness;
mod host;
mod judge;
pub(crate) mod path;
mod picture;
pub(crate) mod programs;
mod proposal;
mod rule;
pub(crate) mod secret;
pub(crate) mod shell;
#[cfg(test)]
pub(crate) mod tests;

pub use guardrail::{
	Area, Check, Guardrail, GuardrailId, Name, Scope, Script, Show, Starting, Swatch,
};
pub use harness::{Amounts, Harness, Reviewer, Stage, Week};
pub(crate) use judge::judge;
pub use judge::{Verdict, commits, only_looks, writes};
pub use picture::{NewShow, NewSwatch};
pub use proposal::{Example, NewScript, Problem, Proposal};
pub use rule::{
	Act, Attempt, BranchUse, Branches, Deed, Hit, Limit, Measure, PathUse, Place, SecretKind,
	Service, Watch,
};
pub(crate) use secret::find as secrets;
