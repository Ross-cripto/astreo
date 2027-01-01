use super::{live_watchers, reload_once, tick};
use crate::workspace::{self, OpenError, compare::CompareTarget, watch};
use std::{
    fs,
    time::{Duration, Instant},
};

use crate::workspace::git::fixtures;

const WATCH_TIMEOUT: Duration = Duration::from_secs(5);

#[test]
#[ignore = "Requiere FSEvents de macOS fuera del sandbox; ejecutar con --ignored"]
fn comparison_live_watches_the_other_working_tree() {
    let directory = fixtures::repository();
    let other_directory = tempfile::tempdir().unwrap();
    let other = other_directory.path().join("other");
    fixtures::run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", other.to_str().unwrap()],
    );
    let target = CompareTarget::Worktree {
        path: other.clone(),
    };
    let previous = workspace::load_target(directory.path(), &target).unwrap();
    let watchers = live_watchers(&previous).unwrap();
    std::thread::sleep(Duration::from_millis(watch::QUIET_MS + watch::POLL_MS));
    assert!(tick(&watchers).unwrap_or_else(|error| panic!("{}", error.reason)));
    fs::write(other.join("file.txt"), b"changed only there\n").unwrap();
    let started = Instant::now();
    let next = loop {
        if tick(&watchers).unwrap_or_else(|error| panic!("{}", error.reason)) {
            break reload_once(&previous).unwrap_or_else(|error| panic!("{}", error.reason));
        }
        assert!(
            started.elapsed() < WATCH_TIMEOUT,
            "El segundo observador no anunció el cambio"
        );
        std::thread::sleep(Duration::from_millis(watch::POLL_MS));
    };
    let file = next
        .files
        .iter()
        .find(|file| file.path.to_str() == Some("file.txt"))
        .unwrap();
    assert_eq!(
        file.base_identity,
        crate::seen::ContentIdentity::of(b"changed only there\n")
    );
    assert_eq!(file.content.as_deref(), Some(b"old\n".as_slice()));
}

#[test]
#[ignore = "Requiere FSEvents de macOS fuera del sandbox; ejecutar con --ignored"]
fn comparison_live_detects_removed_other_worktree() {
    let directory = fixtures::repository();
    let other_directory = tempfile::tempdir().unwrap();
    let other = other_directory.path().join("other");
    fixtures::run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", other.to_str().unwrap()],
    );
    let target = CompareTarget::Worktree {
        path: other.clone(),
    };
    let previous = workspace::load_target(directory.path(), &target).unwrap();
    let watchers = live_watchers(&previous).unwrap();
    fixtures::run_git(
        directory.path(),
        &["worktree", "remove", other.to_str().unwrap()],
    );
    let error = tick(&watchers).expect_err("El worktree ya no existe");
    assert!(error.comparison_gone);
    assert!(error.reason.contains("ya no existe"));
    assert!(matches!(
        live_watchers(&previous),
        Err(OpenError::ComparisonGone(_))
    ));
}
