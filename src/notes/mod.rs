pub mod anchor;
pub mod export;
pub mod handoff;
pub mod store;

use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub id: u64,
    pub path: PathBuf,
    pub anchor: Anchor,
    pub body: String,
    pub state: NoteState,
    pub created_at: u64,
    pub updated_at: u64,
}

pub use store::NewNote;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Anchor {
    File,
    Line { number: usize, text: String },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum NoteState {
    Open,
    Resolved,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteEvent {
    Resolve,
    Reopen,
    Delete,
}

const TRANSITIONS: &[(NoteState, NoteEvent, Option<NoteState>)] = &[
    (
        NoteState::Open,
        NoteEvent::Resolve,
        Some(NoteState::Resolved),
    ),
    (
        NoteState::Resolved,
        NoteEvent::Reopen,
        Some(NoteState::Open),
    ),
    (NoteState::Open, NoteEvent::Delete, None),
    (NoteState::Resolved, NoteEvent::Delete, None),
];
#[derive(Debug, PartialEq, Eq)]
pub struct IllegalTransition;
impl std::fmt::Display for IllegalTransition {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Transición de nota no permitida")
    }
}
impl std::error::Error for IllegalTransition {}
pub fn transition(
    from: NoteState,
    event: NoteEvent,
) -> Result<Option<NoteState>, IllegalTransition> {
    TRANSITIONS
        .iter()
        .find(|(source, candidate, _)| *source == from && *candidate == event)
        .map(|(_, _, destination)| *destination)
        .ok_or(IllegalTransition)
}
pub fn can_edit(state: NoteState) -> bool {
    state == NoteState::Open
}
pub const SECONDS_PER_MINUTE: u64 = 60;
pub const SECONDS_PER_HOUR: u64 = 60 * SECONDS_PER_MINUTE;
pub const SECONDS_PER_DAY: u64 = 24 * SECONDS_PER_HOUR;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn new_id() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
        ^ COUNTER.fetch_add(1, Ordering::Relaxed)
}
