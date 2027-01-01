pub mod menu;

use crate::workspace::compare::CompareTarget;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonState {
    Uncommitted,
    Comparing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonEvent {
    Loaded,
    Returned,
    Vanished,
}

pub const TRANSITIONS: &[(ComparisonState, ComparisonEvent, ComparisonState)] = &[
    (
        ComparisonState::Uncommitted,
        ComparisonEvent::Loaded,
        ComparisonState::Comparing,
    ),
    (
        ComparisonState::Comparing,
        ComparisonEvent::Loaded,
        ComparisonState::Comparing,
    ),
    (
        ComparisonState::Comparing,
        ComparisonEvent::Returned,
        ComparisonState::Uncommitted,
    ),
    (
        ComparisonState::Comparing,
        ComparisonEvent::Vanished,
        ComparisonState::Uncommitted,
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IllegalComparisonTransition {
    pub from: ComparisonState,
    pub event: ComparisonEvent,
}

impl fmt::Display for IllegalComparisonTransition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Transición de comparación no permitida: {:?} / {:?}",
            self.from, self.event
        )
    }
}

impl std::error::Error for IllegalComparisonTransition {}

pub fn transition(
    from: ComparisonState,
    event: ComparisonEvent,
) -> Result<ComparisonState, IllegalComparisonTransition> {
    TRANSITIONS
        .iter()
        .find(|entry| entry.0 == from && entry.1 == event)
        .map(|entry| entry.2)
        .ok_or(IllegalComparisonTransition { from, event })
}

pub fn state_of(target: &CompareTarget) -> ComparisonState {
    match target {
        CompareTarget::Uncommitted => ComparisonState::Uncommitted,
        CompareTarget::Branch { .. }
        | CompareTarget::Commit { .. }
        | CompareTarget::Worktree { .. } => ComparisonState::Comparing,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoadPurpose {
    Open,
    Reload(CompareTarget),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallOutcome {
    Reset,
    Apply(ComparisonEvent),
}

pub fn load_target_for(purpose: &LoadPurpose) -> CompareTarget {
    match purpose {
        LoadPurpose::Open => CompareTarget::Uncommitted,
        LoadPurpose::Reload(target) => target.clone(),
    }
}

pub fn install_outcome(purpose: &LoadPurpose, vanished: bool) -> InstallOutcome {
    if vanished {
        return InstallOutcome::Apply(ComparisonEvent::Vanished);
    }
    match purpose {
        LoadPurpose::Open | LoadPurpose::Reload(CompareTarget::Uncommitted) => {
            InstallOutcome::Reset
        }
        LoadPurpose::Reload(_) => InstallOutcome::Apply(ComparisonEvent::Loaded),
    }
}

pub fn return_needed(current: &CompareTarget, pending: Option<&CompareTarget>) -> bool {
    *current != CompareTarget::Uncommitted
        || pending.is_some_and(|target| *target != CompareTarget::Uncommitted)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestKind {
    Comparison,
    Menu,
    Counts,
    Siblings,
    CommitLookup,
    Reload,
}

#[derive(Clone, Debug, Default)]
pub struct RequestIds {
    comparison: u64,
    menu: u64,
    counts: u64,
    siblings: u64,
    commit_lookup: u64,
    reload: u64,
}

impl RequestIds {
    pub fn begin(&mut self, kind: RequestKind) -> u64 {
        let counter = match kind {
            RequestKind::Comparison => &mut self.comparison,
            RequestKind::Menu => &mut self.menu,
            RequestKind::Counts => &mut self.counts,
            RequestKind::Siblings => &mut self.siblings,
            RequestKind::CommitLookup => &mut self.commit_lookup,
            RequestKind::Reload => &mut self.reload,
        };
        *counter = counter
            .checked_add(1)
            .expect("Se agotaron los identificadores de solicitudes");
        *counter
    }

    pub fn is_latest(&self, kind: RequestKind, request_id: u64) -> bool {
        let latest = match kind {
            RequestKind::Comparison => self.comparison,
            RequestKind::Menu => self.menu,
            RequestKind::Counts => self.counts,
            RequestKind::Siblings => self.siblings,
            RequestKind::CommitLookup => self.commit_lookup,
            RequestKind::Reload => self.reload,
        };
        request_id != 0 && latest == request_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [ComparisonState; 2] = [ComparisonState::Uncommitted, ComparisonState::Comparing];
    const EVENTS: [ComparisonEvent; 3] = [
        ComparisonEvent::Loaded,
        ComparisonEvent::Returned,
        ComparisonEvent::Vanished,
    ];

    #[test]
    fn legal_comparison_transitions() {
        let expected = [
            (
                ComparisonState::Uncommitted,
                ComparisonEvent::Loaded,
                ComparisonState::Comparing,
            ),
            (
                ComparisonState::Comparing,
                ComparisonEvent::Loaded,
                ComparisonState::Comparing,
            ),
            (
                ComparisonState::Comparing,
                ComparisonEvent::Returned,
                ComparisonState::Uncommitted,
            ),
            (
                ComparisonState::Comparing,
                ComparisonEvent::Vanished,
                ComparisonState::Uncommitted,
            ),
        ];
        assert_eq!(TRANSITIONS, expected);
        for (from, event, to) in expected {
            assert_eq!(transition(from, event), Ok(to));
        }
        assert_eq!(
            state_of(&CompareTarget::Uncommitted),
            ComparisonState::Uncommitted
        );
        assert_eq!(
            state_of(&CompareTarget::Branch {
                refname: "refs/heads/main".into()
            }),
            ComparisonState::Comparing
        );
        assert_eq!(
            state_of(&CompareTarget::Commit {
                oid: "a".repeat(40)
            }),
            ComparisonState::Comparing
        );
        assert_eq!(
            state_of(&CompareTarget::Worktree {
                path: "/other".into()
            }),
            ComparisonState::Comparing
        );
    }

    #[test]
    fn illegal_comparison_transitions_are_rejected() {
        for from in STATES {
            for event in EVENTS {
                let allowed = TRANSITIONS
                    .iter()
                    .any(|entry| entry.0 == from && entry.1 == event);
                if !allowed {
                    assert_eq!(
                        transition(from, event),
                        Err(IllegalComparisonTransition { from, event })
                    );
                }
            }
        }
    }

    #[test]
    fn install_outcome_table() {
        let branch = CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        };
        for (purpose, vanished, expected) in [
            (LoadPurpose::Open, false, InstallOutcome::Reset),
            (
                LoadPurpose::Reload(CompareTarget::Uncommitted),
                false,
                InstallOutcome::Reset,
            ),
            (
                LoadPurpose::Reload(branch.clone()),
                false,
                InstallOutcome::Apply(ComparisonEvent::Loaded),
            ),
            (
                LoadPurpose::Reload(branch),
                true,
                InstallOutcome::Apply(ComparisonEvent::Vanished),
            ),
        ] {
            assert_eq!(install_outcome(&purpose, vanished), expected);
        }
    }

    #[test]
    fn return_needed_table() {
        let uncommitted = CompareTarget::Uncommitted;
        let branch = CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        };
        for (current, pending, expected) in [
            (&uncommitted, None, false),
            (&uncommitted, Some(&uncommitted), false),
            (&uncommitted, Some(&branch), true),
            (&branch, None, true),
            (&branch, Some(&uncommitted), true),
            (&branch, Some(&branch), true),
        ] {
            assert_eq!(return_needed(current, pending), expected);
        }
    }

    #[test]
    fn stale_requests_are_ignored() {
        let kinds = [
            RequestKind::Comparison,
            RequestKind::Menu,
            RequestKind::Counts,
            RequestKind::Siblings,
            RequestKind::CommitLookup,
            RequestKind::Reload,
        ];
        let mut requests = RequestIds::default();
        for kind in kinds {
            assert!(!requests.is_latest(kind, 0));
            let old_request = requests.begin(kind);
            assert!(requests.is_latest(kind, old_request));
            let latest_request = requests.begin(kind);
            assert!(!requests.is_latest(kind, old_request));
            assert!(requests.is_latest(kind, latest_request));
            for other in kinds {
                if other != kind {
                    requests.begin(other);
                }
            }
            assert!(requests.is_latest(kind, latest_request));
        }
    }
}
