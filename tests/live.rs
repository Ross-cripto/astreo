mod common;

use astreo::{
    review::{
        live::{self, LiveState, PillContent, Qualifier},
        model::{ReviewFile, ReviewSet, build_file, build_since_seen},
    },
    seen::{ContentIdentity, RecordMatch, ReviewEvent, ReviewState, SeenStore, transition},
    workspace::{self, status::ChangeKind, watch::Debounce},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

fn file(path: &str, content: &str) -> ReviewFile {
    build_file(
        path.into(),
        ChangeKind::Modified,
        b"old\n".to_vec(),
        content.as_bytes().to_vec(),
    )
    .unwrap()
}

fn review(files: Vec<ReviewFile>) -> Arc<ReviewSet> {
    Arc::new(ReviewSet {
        worktree: "/repo".into(),
        repository: "/repo/.git".into(),
        branch: "main".into(),
        head_commit: Some("head".into()),
        comparison: Default::default(),
        files,
        last_change: None,
        notice: None,
    })
}

fn legal_cases() -> Vec<(ReviewState, ReviewEvent, ReviewState)> {
    use ReviewState::*;
    vec![
        (Pending, ReviewEvent::Mark, Seen),
        (
            Pending,
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Equal,
            },
            Seen,
        ),
        (
            Pending,
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Different,
            },
            Changed,
        ),
        (Seen, ReviewEvent::Unmark, Pending),
        (
            Seen,
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Different,
            },
            Changed,
        ),
        (Changed, ReviewEvent::Mark, Seen),
        (
            Changed,
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Equal,
            },
            Seen,
        ),
    ]
}

#[test]
fn legal_review_transitions() {
    for (from, event, to) in legal_cases() {
        assert_eq!(transition(from, &event).unwrap(), to);
    }
}

#[test]
fn illegal_review_transitions_are_rejected() {
    for from in [
        ReviewState::Pending,
        ReviewState::Seen,
        ReviewState::Changed,
    ] {
        for event in [
            ReviewEvent::Mark,
            ReviewEvent::Unmark,
            ReviewEvent::Scanned {
                matches_record: RecordMatch::NoRecord,
            },
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Equal,
            },
            ReviewEvent::Scanned {
                matches_record: RecordMatch::Different,
            },
        ] {
            if !legal_cases()
                .iter()
                .any(|(source, candidate, _)| *source == from && *candidate == event)
            {
                assert!(transition(from, &event).is_err(), "{from:?} {event:?}");
            }
        }
    }
}

#[test]
fn seen_store_round_trips_with_snapshot() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo Dev", worktree.path()).unwrap();
    let identity = ContentIdentity::of(b"hello");
    store
        .mark(Path::new("a.rs"), identity, Some(b"hello"))
        .unwrap();
    store
        .mark(Path::new("b.bin"), ContentIdentity::of(b"\0"), None)
        .unwrap();
    let store = SeenStore::load_in(support.path(), "Astreo Dev", worktree.path()).unwrap();
    assert_eq!(store.records().len(), 2);
    assert_eq!(
        store.snapshot(Path::new("a.rs")).unwrap(),
        Some(b"hello".to_vec())
    );
    assert_eq!(store.snapshot(Path::new("b.bin")).unwrap(), None);
    assert_eq!(
        astreo::seen::derive(store.record(Path::new("a.rs")), identity),
        ReviewState::Seen
    );
}

#[test]
fn seen_store_writes_only_under_support_dir() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    fs::write(worktree.path().join("a.rs"), b"unchanged").unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo Dev", worktree.path()).unwrap();
    store
        .mark(
            Path::new("a.rs"),
            ContentIdentity::of(b"hello"),
            Some(b"hello"),
        )
        .unwrap();
    store.unmark(Path::new("a.rs")).unwrap();
    assert_eq!(
        fs::read(worktree.path().join("a.rs")).unwrap(),
        b"unchanged"
    );
    assert_eq!(fs::read_dir(worktree.path()).unwrap().count(), 1);
    assert!(
        store
            .mark(Path::new("../escape"), ContentIdentity::of(b""), None)
            .is_err()
    );
}

#[test]
fn corrupt_seen_index_is_set_aside() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    store
        .mark(Path::new("a"), ContentIdentity::of(b"x"), None)
        .unwrap();
    let index = store.location().to_owned();
    fs::write(&index, b"{").unwrap();
    let store = SeenStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert!(store.records().is_empty());
    assert!(store.notice.is_some());
    assert!(fs::read_dir(index.parent().unwrap()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".bad-")
    }));
}

#[test]
fn prune_removes_only_missing_worktrees() {
    let support = tempfile::tempdir().unwrap();
    let existing = tempfile::tempdir().unwrap();
    let missing = tempfile::tempdir().unwrap();
    for worktree in [existing.path(), missing.path()] {
        SeenStore::load_in(support.path(), "Astreo", worktree)
            .unwrap()
            .mark(Path::new("a"), ContentIdentity::of(b"x"), Some(b"x"))
            .unwrap();
    }
    drop(missing);
    assert_eq!(
        SeenStore::prune_in(support.path(), "Astreo").unwrap(),
        (1, vec![])
    );
    assert_eq!(
        SeenStore::load_in(support.path(), "Astreo", existing.path())
            .unwrap()
            .records()
            .len(),
        1
    );
}

#[test]
fn live_reload_reuses_unchanged_files() {
    let directory = common::repository();
    for name in ["a.rs", "b.rs", "c.rs"] {
        fs::write(directory.path().join(name), b"let old = 1;\n").unwrap();
    }
    let previous = workspace::load(directory.path()).unwrap();
    fs::write(directory.path().join("b.rs"), b"let new = 2;\n").unwrap();
    let next = workspace::reload(directory.path(), &previous).unwrap();
    for name in ["a.rs", "c.rs"] {
        let old = previous
            .files
            .iter()
            .find(|file| file.path == Path::new(name))
            .unwrap();
        let new = next
            .files
            .iter()
            .find(|file| file.path == Path::new(name))
            .unwrap();
        assert!(Arc::ptr_eq(
            old.content.as_ref().unwrap(),
            new.content.as_ref().unwrap()
        ));
        assert_eq!(old.identity, new.identity);
    }
}

#[test]
fn watcher_coalesces_bursts() {
    let mut debounce = Debounce::default();
    for millis in (0..=1400).step_by(100) {
        debounce.event(millis);
        assert!(!debounce.fire(millis));
    }
    assert!(debounce.fire(1500));
    assert!(!debounce.fire(1900));
    debounce.event(2000);
    debounce.event(2100);
    assert!(!debounce.fire(2499));
    assert!(debounce.fire(2500));
}

#[test]
fn live_merge_keeps_open_file_and_order() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(
        review(vec![
            file("a.rs", "a"),
            file("b.rs", "b"),
            file("c.rs", "c"),
        ]),
        &seen,
    );
    let next = review(vec![
        file("a0.rs", "new"),
        file("a.rs", "a"),
        file("b.rs", "changed"),
        file("c.rs", "c"),
    ]);
    let merged = live::merge(&initial, next, &seen, Some(Path::new("b.rs")));
    assert_eq!(
        merged.pinned.as_ref().unwrap().identity,
        initial.entries[1].file.identity
    );
    assert_eq!(
        merged
            .entries
            .iter()
            .map(|entry| entry.file.path.to_str().unwrap())
            .collect::<Vec<_>>(),
        ["a.rs", "a0.rs", "b.rs", "c.rs"]
    );
    assert!(merged.arrivals.contains(Path::new("a0.rs")));
}

#[test]
fn live_merge_keeps_departed_until_reload() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a.rs", "a"), file("b.rs", "b")]), &seen);
    let merged = live::merge(
        &initial,
        review(vec![file("b.rs", "b")]),
        &seen,
        Some(Path::new("a.rs")),
    );
    assert!(merged.entries[0].departed);
    assert_eq!(merged.present_count(), 1);
    assert_eq!(
        LiveState::new(merged.review.clone(), &seen).entries.len(),
        1
    );
}

#[test]
fn live_merge_remaps_current_index_by_path() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a.rs", "a"), file("b.rs", "b")]), &seen);
    let merged = live::merge(
        &initial,
        review(vec![
            file("0.rs", "0"),
            file("a.rs", "a"),
            file("b.rs", "b"),
        ]),
        &seen,
        Some(Path::new("b.rs")),
    );
    assert_eq!(merged.index_of(Path::new("b.rs")), Some(2));
}

#[test]
fn seen_file_that_changes_becomes_changed_and_named_in_pill() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let original = file("a.rs", "a");
    seen.mark(
        &original.path,
        original.identity,
        original.content.as_deref(),
    )
    .unwrap();
    let initial = LiveState::new(review(vec![original]), &seen);
    let merged = live::merge(&initial, review(vec![file("a.rs", "b")]), &seen, None);
    assert_eq!(merged.states[Path::new("a.rs")], ReviewState::Changed);
    assert_eq!(
        merged.pill.unwrap().copy(),
        "Cambió a.rs, que ya habías visto"
    );
}

#[test]
fn pill_copy_variants() {
    for (names, expected) in [
        (vec!["a.ts"], "Cambió a.ts"),
        (vec!["a.ts", "b.ts"], "Cambió a.ts y b.ts"),
        (
            vec!["a.ts", "b.ts", "c.ts", "d.ts"],
            "Cambió a.ts, b.ts y 2 más",
        ),
    ] {
        let pill = PillContent::from_names(
            names
                .into_iter()
                .map(|name| (PathBuf::from(name), Qualifier::default()))
                .collect(),
        );
        assert_eq!(pill.copy(), expected);
    }
    let pill = PillContent::from_names(vec![(
        "a.ts".into(),
        Qualifier {
            was_seen: true,
            is_open: true,
        },
    )]);
    assert_eq!(
        pill.copy(),
        "Cambió a.ts, que ya habías visto, que tienes abierto"
    );
}

#[test]
fn mark_seen_jumps_to_next_pending() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let files = vec![
        file("a", "a"),
        file("b", "b"),
        file("c", "c"),
        file("d", "d"),
    ];
    for index in [0, 2] {
        seen.mark(
            &files[index].path,
            files[index].identity,
            files[index].content.as_deref(),
        )
        .unwrap();
    }
    let mut state = LiveState::new(review(files), &seen);
    assert_eq!(
        state
            .apply_mark(Path::new("b"), &ReviewEvent::Mark)
            .unwrap(),
        Some((3, 0))
    );
    assert_eq!(state.states[Path::new("b")], ReviewState::Seen);
    assert_eq!(
        state
            .apply_mark(Path::new("a"), &ReviewEvent::Unmark)
            .unwrap(),
        None
    );
}

#[test]
fn since_seen_diff_shows_only_new_changes() {
    let current = build_file(
        "file.txt".into(),
        ChangeKind::Modified,
        b"x\n".to_vec(),
        b"x\none\ntwo\n".to_vec(),
    )
    .unwrap();
    let since = build_since_seen(&current, b"x\none\n".to_vec()).unwrap();
    assert_eq!(since.sections.len(), 1);
    let added = since
        .lines
        .iter()
        .filter(|line| line.kind == astreo::review::diff::LineKind::Added)
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(added, ["two"]);
}

#[test]
fn live_merge_pins_open_diff_when_head_changes_without_new_content() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a.rs", "same")]), &seen);
    let mut next = (*review(vec![file("a.rs", "same")])).clone();
    next.head_commit = Some("different-head".into());
    let merged = live::merge(&initial, Arc::new(next), &seen, Some(Path::new("a.rs")));
    assert!(merged.pinned.is_some());
}

#[test]
fn live_merge_keeps_first_snapshot_across_multiple_updates() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a", "first")]), &seen);
    let second = live::merge(
        &initial,
        review(vec![file("a", "second")]),
        &seen,
        Some(Path::new("a")),
    );
    let third = live::merge(
        &second,
        review(vec![file("a", "third")]),
        &seen,
        Some(Path::new("a")),
    );
    assert_eq!(
        third.pinned.unwrap().content.as_deref(),
        Some(b"first".as_slice())
    );
}

#[test]
fn opening_all_named_files_dismisses_pill_including_overflow() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(Vec::new()), &seen);
    let mut merged = live::merge(
        &initial,
        review(vec![file("a", "a"), file("b", "b"), file("c", "c")]),
        &seen,
        None,
    );
    merged.opened(Path::new("a"));
    merged.opened(Path::new("b"));
    assert!(merged.pill.is_some());
    merged.opened(Path::new("c"));
    assert!(merged.pill.is_none());
    assert!(merged.arrivals.is_empty());
}

#[test]
fn departed_file_reappears_and_seen_content_return_restores_check() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let original = file("a", "original");
    seen.mark(
        &original.path,
        original.identity,
        original.content.as_deref(),
    )
    .unwrap();
    let initial = LiveState::new(review(vec![original.clone()]), &seen);
    let changed = live::merge(&initial, review(vec![file("a", "changed")]), &seen, None);
    let departed = live::merge(&changed, review(vec![]), &seen, None);
    let restored = live::merge(&departed, review(vec![original]), &seen, None);
    assert_eq!(restored.entries.len(), 1);
    assert!(!restored.entries[0].departed);
    assert_eq!(restored.state(Path::new("a")), ReviewState::Seen);
}

#[test]
fn marking_pinned_content_does_not_mark_unread_live_bytes_seen() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a", "original")]), &seen);
    let mut updated = live::merge(
        &initial,
        review(vec![file("a", "unread")]),
        &seen,
        Some(Path::new("a")),
    );
    let pinned = updated.pinned.clone().unwrap();
    seen.mark(&pinned.path, pinned.identity, pinned.content.as_deref())
        .unwrap();
    updated
        .apply_mark(&pinned.path, &ReviewEvent::Mark)
        .unwrap();
    let merged = live::merge(
        &updated,
        updated.review.clone(),
        &seen,
        Some(Path::new("a")),
    );
    assert_eq!(merged.state(Path::new("a")), ReviewState::Changed);
    assert_eq!(
        seen.snapshot(Path::new("a")).unwrap(),
        Some(b"original".to_vec())
    );
}

#[test]
fn since_seen_identical_copy_has_no_sections() {
    let current = file("a.txt", "same");
    assert!(
        build_since_seen(&current, b"same".to_vec())
            .unwrap()
            .sections
            .is_empty()
    );
}

#[test]
fn leaving_changed_open_file_updates_pill_qualifier() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("a", "a"), file("b", "b")]), &seen);
    let mut merged = live::merge(
        &initial,
        review(vec![file("a", "changed"), file("b", "b")]),
        &seen,
        Some(Path::new("a")),
    );
    merged.opened(Path::new("b"));
    assert_eq!(merged.pill.unwrap().copy(), "Cambió a");
}

#[test]
fn show_new_skips_files_that_departed_after_arriving() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("open", "open")]), &seen);
    let arrived = live::merge(
        &initial,
        review(vec![file("a", "a"), file("b", "b"), file("open", "open")]),
        &seen,
        Some(Path::new("open")),
    );
    let departed = live::merge(
        &arrived,
        review(vec![file("b", "b"), file("open", "open")]),
        &seen,
        Some(Path::new("open")),
    );
    assert_eq!(departed.first_new(Some(Path::new("open"))), Some(1));
}

#[test]
fn snapshot_rejects_bytes_that_do_not_match_seen_identity() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    seen.mark(
        Path::new("a"),
        ContentIdentity::of(b"original"),
        Some(b"original"),
    )
    .unwrap();
    let snapshot_name = seen
        .record(Path::new("a"))
        .unwrap()
        .snapshot
        .as_ref()
        .unwrap();
    fs::write(
        seen.location().with_extension("").join(snapshot_name),
        b"mismatched",
    )
    .unwrap();
    assert!(seen.snapshot(Path::new("a")).is_err());
}

#[test]
fn content_identity_has_stable_fnv_vectors() {
    assert_eq!(ContentIdentity::of(b"").hex(), "cbf29ce484222325");
    assert_eq!(ContentIdentity::of(b"hello").hex(), "a430d84680aabd0b");
}

#[test]
fn navigation_uses_shown_section_count_before_advancing_files() {
    let files = vec![file("a.txt", "one\ntwo\nthree\n"), file("b.txt", "next\n")];
    let review = review(files);
    assert_eq!(
        review.section_destination_with_count(0, 0, true, 1),
        Some((1, 0))
    );
    assert_eq!(
        review.section_destination_with_count(0, 0, true, 2),
        Some((0, 1))
    );
    assert_eq!(
        review.section_destination_with_count(0, 1, false, 2),
        Some((0, 0))
    );
}

#[test]
fn leaving_pinned_file_makes_it_an_arrival() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("b", "before"), file("c", "c")]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after"), file("c", "c")]),
        &seen,
        Some(Path::new("b")),
    );
    changed.opened(Path::new("c"));
    assert!(changed.arrivals.contains(Path::new("b")));
    assert_eq!(changed.first_new(Some(Path::new("c"))), Some(0));
    assert_eq!(changed.pill.as_ref().unwrap().copy(), "Cambió b");
}

#[test]
fn store_recovery_rebuilds_states_through_the_chart() {
    let support = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    store
        .mark(Path::new("a"), ContentIdentity::of(b"a"), None)
        .unwrap();
    store
        .mark(Path::new("b"), ContentIdentity::of(b"before"), None)
        .unwrap();
    let files = review(vec![file("a", "a"), file("b", "after"), file("c", "c")]);
    let initial = LiveState::new(files.clone(), &store);
    assert_eq!(initial.state(Path::new("a")), ReviewState::Seen);
    assert_eq!(initial.state(Path::new("b")), ReviewState::Changed);
    assert_eq!(initial.state(Path::new("c")), ReviewState::Pending);
    fs::write(store.location(), b"{").unwrap();
    store
        .mark(Path::new("c"), ContentIdentity::of(b"c"), None)
        .unwrap();
    let rebuilt = live::merge(&initial, files, &store, None);
    assert_eq!(rebuilt.state(Path::new("a")), ReviewState::Pending);
    assert_eq!(rebuilt.state(Path::new("b")), ReviewState::Pending);
    assert_eq!(rebuilt.state(Path::new("c")), ReviewState::Seen);
}

#[test]
fn review_access_does_not_clone_the_set() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let state = LiveState::new(review(vec![file("b", "before")]), &seen);
    let first = state.display_review();
    let original_count = Arc::strong_count(&first);
    for _ in 0..10 {
        let next = state.display_review();
        assert!(Arc::ptr_eq(&first, &next));
        assert_eq!(Arc::strong_count(&first), original_count + 1);
    }
    assert_eq!(Arc::strong_count(&first), original_count);
}

#[test]
fn invalid_seen_index_is_quarantined() {
    for invalid in [
        serde_json::json!({"worktree":"/other", "records":{}}),
        serde_json::json!({"worktree":"/repo", "records":{"/absolute":{"identity":"cbf29ce484222325","seen_at":0,"snapshot":null}}}),
    ] {
        let support = tempfile::tempdir().unwrap();
        let store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let index = store.location().to_owned();
        fs::create_dir_all(index.parent().unwrap()).unwrap();
        fs::write(&index, serde_json::to_vec(&invalid).unwrap()).unwrap();
        let recovered = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        assert!(recovered.records().is_empty());
        assert!(recovered.notice.is_some());
        assert!(fs::read_dir(index.parent().unwrap()).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".bad-")
        }));
    }
}

#[test]
fn unreadable_seen_index_still_allows_marking() {
    let support = tempfile::tempdir().unwrap();
    let store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let index = store.location().to_owned();
    fs::create_dir_all(&index).unwrap();
    let mut recovered = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(recovered.notice.is_some());
    assert!(!recovered.persist);
    let warning = recovered
        .mark(Path::new("memory"), ContentIdentity::of(b"memory"), None)
        .unwrap();
    assert!(warning.is_some());
    assert!(recovered.record(Path::new("memory")).is_some());
    fs::remove_dir(&index).unwrap();
    recovered
        .mark(Path::new("b"), ContentIdentity::of(b"b"), Some(b"b"))
        .unwrap();
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(saved.record(Path::new("b")).is_some());
}

#[test]
fn pinned_file_keeps_header_state() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let original = file("b", "before");
    seen.mark(
        &original.path,
        original.identity,
        original.content.as_deref(),
    )
    .unwrap();
    let initial = LiveState::new(review(vec![original]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after")]),
        &seen,
        Some(Path::new("b")),
    );
    assert_eq!(changed.shown_state(Path::new("b")), ReviewState::Seen);
    assert_eq!(
        changed.display.files[0].content.as_deref(),
        Some(b"before".as_slice())
    );
    changed.refresh_open();
    assert_eq!(changed.shown_state(Path::new("b")), ReviewState::Changed);
    assert_eq!(
        changed.display.files[0].content.as_deref(),
        Some(b"after".as_slice())
    );
}

#[test]
fn mark_saves_index_before_dropping_old_snapshot() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    seen.mark(
        Path::new("b"),
        ContentIdentity::of(b"before"),
        Some(b"before"),
    )
    .unwrap();
    let old_name = seen
        .record(Path::new("b"))
        .unwrap()
        .snapshot
        .clone()
        .unwrap();
    let old_snapshot = seen.location().with_extension("").join(&old_name);
    fs::remove_file(&old_snapshot).unwrap();
    fs::create_dir(&old_snapshot).unwrap();
    let warning = seen
        .mark(
            Path::new("b"),
            ContentIdentity::of(b"after"),
            Some(b"after"),
        )
        .unwrap();
    assert!(warning.is_some());
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert_eq!(
        saved.snapshot(Path::new("b")).unwrap(),
        Some(b"after".to_vec())
    );
    assert_ne!(
        saved.record(Path::new("b")).unwrap().snapshot.as_deref(),
        Some(old_name.as_str())
    );
}

#[test]
fn unmark_after_save_returns_warning_not_error() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    seen.mark(
        Path::new("b"),
        ContentIdentity::of(b"before"),
        Some(b"before"),
    )
    .unwrap();
    let snapshot = seen.location().with_extension("").join(
        seen.record(Path::new("b"))
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap(),
    );
    fs::remove_file(&snapshot).unwrap();
    fs::create_dir(&snapshot).unwrap();
    assert!(seen.unmark(Path::new("b")).unwrap().is_some());
    assert!(seen.record(Path::new("b")).is_none());
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(saved.record(Path::new("b")).is_none());
}

#[test]
fn prune_keeps_unmounted_and_skips_bad_entries() {
    let support = tempfile::tempdir().unwrap();
    let worktrees = tempfile::tempdir().unwrap();
    let unmounted = worktrees.path().join("missing-parent/x");
    let deleted = worktrees.path().join("deleted");
    let bad = worktrees.path().join("bad");
    let mut locations = Vec::new();
    for worktree in [&unmounted, &bad, &deleted] {
        let mut store = SeenStore::load_in(support.path(), "Astreo", worktree).unwrap();
        store
            .mark(Path::new("b"), ContentIdentity::of(b"b"), Some(b"b"))
            .unwrap();
        locations.push(store.location().to_owned());
    }
    fs::remove_file(&locations[1]).unwrap();
    fs::create_dir(&locations[1]).unwrap();
    let (pruned, warnings) = SeenStore::prune_in(support.path(), "Astreo").unwrap();
    assert_eq!(pruned, 1);
    assert!(!warnings.is_empty());
    assert!(locations[0].exists());
    assert!(locations[1].exists());
    assert!(!locations[2].exists());
}

#[test]
fn merge_scales_linearly() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let count = if cfg!(debug_assertions) { 2000 } else { 5000 };
    let prototype = file("prototype", "before");
    let mut files = Vec::new();
    for index in 0..count {
        let mut next_file = prototype.clone();
        next_file.path = format!("file-{index:05}").into();
        files.push(next_file);
    }
    let initial = LiveState::new(review(files.clone()), &seen);
    files[count / 2] = file(&format!("file-{:05}", count / 2), "after");
    let next = review(files);
    let started = std::time::Instant::now();
    let merged = live::merge(&initial, next, &seen, None);
    let elapsed = started.elapsed();
    let limit = if cfg!(debug_assertions) { 200 } else { 50 };
    assert!(
        elapsed < std::time::Duration::from_millis(limit),
        "{elapsed:?}"
    );
    assert_eq!(merged.arrivals.len(), 1);
}

#[test]
fn failed_mark_keeps_previous_snapshot_and_index() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    seen.mark(
        Path::new("b"),
        ContentIdentity::of(b"before"),
        Some(b"before"),
    )
    .unwrap();
    let previous = seen.record(Path::new("b")).unwrap().snapshot.clone();
    let index = seen.location().to_owned();
    let index_bytes = fs::read(&index).unwrap();
    let new_snapshot = index.with_extension("").join(format!(
        "{}-{}.snap",
        ContentIdentity::of(b"b").hex(),
        ContentIdentity::of(b"after").hex()
    ));
    fs::create_dir(&new_snapshot).unwrap();
    assert!(
        seen.mark(
            Path::new("b"),
            ContentIdentity::of(b"after"),
            Some(b"after")
        )
        .is_err()
    );
    assert_eq!(fs::read(index).unwrap(), index_bytes);
    assert_eq!(seen.record(Path::new("b")).unwrap().snapshot, previous);
    assert_eq!(
        seen.snapshot(Path::new("b")).unwrap(),
        Some(b"before".to_vec())
    );
}

#[test]
fn prune_removes_orphan_snapshots_without_touching_referenced_copies() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    seen.mark(Path::new("b"), ContentIdentity::of(b"b"), Some(b"b"))
        .unwrap();
    let orphan = seen.location().with_extension("").join("orphan.snap");
    fs::write(&orphan, b"orphan").unwrap();
    assert_eq!(
        SeenStore::prune_in(support.path(), "Astreo").unwrap(),
        (0, vec![])
    );
    assert!(!orphan.exists());
    assert_eq!(seen.snapshot(Path::new("b")).unwrap(), Some(b"b".to_vec()));
}

#[test]
fn live_loop_retries_after_reload_error() {
    let mut retry = live::LiveRetry::default();
    retry.failed(100, "repo ocupado");
    assert!(retry.notice.as_deref().unwrap().contains("se reintenta"));
    assert!(retry.waiting(1599));
    assert!(!retry.waiting(1600));
    assert!(retry.needs_reload());
    retry.succeeded();
    assert!(retry.notice.is_none());
    assert!(!retry.needs_reload());
}

#[test]
fn unmarking_a_pinned_seen_file_uses_the_frozen_state() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let original = file("b", "before");
    seen.mark(
        &original.path,
        original.identity,
        original.content.as_deref(),
    )
    .unwrap();
    let initial = LiveState::new(review(vec![original]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after")]),
        &seen,
        Some(Path::new("b")),
    );
    seen.unmark(Path::new("b")).unwrap();
    changed
        .apply_mark(Path::new("b"), &ReviewEvent::Unmark)
        .unwrap();
    let latest = live::merge(
        &changed,
        changed.review.clone(),
        &seen,
        Some(Path::new("b")),
    );
    assert_eq!(latest.state(Path::new("b")), ReviewState::Pending);
    assert_eq!(latest.shown_state(Path::new("b")), ReviewState::Pending);
}

#[test]
fn leaving_a_departed_pin_does_not_make_it_an_arrival() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("b", "before"), file("c", "c")]), &seen);
    let changed = live::merge(
        &initial,
        review(vec![file("b", "after"), file("c", "c")]),
        &seen,
        Some(Path::new("b")),
    );
    let mut departed = live::merge(
        &changed,
        review(vec![file("c", "c")]),
        &seen,
        Some(Path::new("b")),
    );
    assert_eq!(departed.first_new(Some(Path::new("b"))), None);
    departed.opened(Path::new("c"));
    assert!(!departed.arrivals.contains(Path::new("b")));
}

#[test]
fn prune_removes_orphans_left_before_an_index_was_committed() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    seen.mark(Path::new("b"), ContentIdentity::of(b"b"), Some(b"b"))
        .unwrap();
    let snapshot = seen.location().with_extension("").join(
        seen.record(Path::new("b"))
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap(),
    );
    fs::remove_file(seen.location()).unwrap();
    assert_eq!(
        SeenStore::prune_in(support.path(), "Astreo").unwrap(),
        (0, vec![])
    );
    assert!(!snapshot.exists());
}

#[test]
fn selecting_a_section_in_a_pinned_file_keeps_its_pill() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("b", "before"), file("c", "c")]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after"), file("c", "c")]),
        &seen,
        Some(Path::new("b")),
    );
    changed.opened(Path::new("b"));
    assert_eq!(
        changed.pill.as_ref().unwrap().copy(),
        "Cambió b, que tienes abierto"
    );
    changed.opened(Path::new("c"));
    assert_eq!(changed.pill.as_ref().unwrap().copy(), "Cambió b");
    assert!(changed.arrivals.contains(Path::new("b")));
}

#[test]
fn delayed_unmark_keeps_disk_and_ui_in_sync_after_leaving_a_pin() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let original = file("b", "before");
    seen.mark(
        &original.path,
        original.identity,
        original.content.as_deref(),
    )
    .unwrap();
    let initial = LiveState::new(review(vec![original, file("c", "c")]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after"), file("c", "c")]),
        &seen,
        Some(Path::new("b")),
    );
    let opened_state = changed.shown_state(Path::new("b"));
    let event = ReviewEvent::from(opened_state.mark_event());
    changed.opened(Path::new("c"));
    seen.unmark(Path::new("b")).unwrap();
    changed
        .complete_mark(Path::new("b"), &event, opened_state)
        .unwrap();
    assert_eq!(changed.state(Path::new("b")), ReviewState::Pending);
    assert!(seen.record(Path::new("b")).is_none());
}

#[test]
fn snapshot_cleanup_preserves_marks_saved_after_the_read_started() {
    let support = tempfile::tempdir().unwrap();
    let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    seen.mark(Path::new("b"), ContentIdentity::of(b"b"), Some(b"b"))
        .unwrap();
    let mut snapshot_reader = seen.clone();
    seen.mark(Path::new("c"), ContentIdentity::of(b"c"), Some(b"c"))
        .unwrap();
    snapshot_reader.discard_snapshot(Path::new("b")).unwrap();
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(saved.record(Path::new("c")).is_some());
    assert_eq!(saved.snapshot(Path::new("c")).unwrap(), Some(b"c".to_vec()));
    assert!(saved.record(Path::new("b")).unwrap().snapshot.is_none());
}

#[test]
fn mark_on_pinned_file_updates_shown_state() {
    let support = tempfile::tempdir().unwrap();
    let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("b", "before")]), &seen);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after")]),
        &seen,
        Some(Path::new("b")),
    );
    changed
        .apply_mark(Path::new("b"), &ReviewEvent::Mark)
        .unwrap();
    assert_eq!(changed.shown_state(Path::new("b")), ReviewState::Seen);
    changed
        .apply_mark(Path::new("b"), &ReviewEvent::Unmark)
        .unwrap();
    assert_eq!(changed.shown_state(Path::new("b")), ReviewState::Pending);
    assert!(changed.pinned.is_some());
}

#[test]
fn index_corrupted_after_load_is_quarantined_on_mark() {
    let support = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    store
        .mark(Path::new("a"), ContentIdentity::of(b"a"), None)
        .unwrap();
    std::fs::write(store.location(), b"{").unwrap();
    store
        .mark(Path::new("b"), ContentIdentity::of(b"b"), None)
        .unwrap();
    assert!(store.record(Path::new("b")).is_some());
    assert!(!store.persist);
    assert!(store.notice.is_some());
    assert!(
        std::fs::read_dir(store.location().parent().unwrap())
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".bad-"))
    );
    store
        .mark(Path::new("c"), ContentIdentity::of(b"c"), None)
        .unwrap();
    assert!(store.persist);
    assert!(store.notice.is_none());
    assert!(store.record(Path::new("b")).is_some());
}

#[test]
fn prune_quarantines_invalid_index_once() {
    let support = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    store
        .mark(Path::new("a"), ContentIdentity::of(b"a"), None)
        .unwrap();
    std::fs::write(store.location(), b"{").unwrap();
    let (_, warnings) = SeenStore::prune_in(support.path(), "Astreo").unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(!store.location().exists());
    assert!(
        SeenStore::prune_in(support.path(), "Astreo")
            .unwrap()
            .1
            .is_empty()
    );
}

#[test]
fn live_reload_rejects_a_different_worktree() {
    let parent = common::repository();
    let nested = parent.path().join("nested");
    fs::create_dir(&nested).unwrap();
    common::run_git(&nested, &["init", "-q"]);
    fs::write(nested.join("b"), b"before").unwrap();
    let previous = workspace::load(&nested).unwrap();
    fs::remove_dir_all(nested.join(".git")).unwrap();
    let result = workspace::reload(&nested, &previous);
    assert!(matches!(result, Err(workspace::OpenError::WorktreeChanged)));
}

#[test]
fn unreadable_index_is_never_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let support = tempfile::tempdir().unwrap();
    let mut original = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    original
        .mark(Path::new("old"), ContentIdentity::of(b"old"), None)
        .unwrap();
    let location = original.location().to_owned();
    let bytes = fs::read(&location).unwrap();
    fs::set_permissions(&location, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&location).is_ok() {
        fs::set_permissions(&location, fs::Permissions::from_mode(0o644)).unwrap();
        eprintln!("skipping: chmod does not prevent reading the index (root)");
        return;
    }
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(
        store
            .mark(
                Path::new("first"),
                ContentIdentity::of(b"first"),
                Some(b"first")
            )
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .mark(Path::new("second"), ContentIdentity::of(b"second"), None)
            .unwrap()
            .is_some()
    );
    assert!(store.record(Path::new("first")).is_some());
    assert!(store.record(Path::new("second")).is_some());
    fs::set_permissions(&location, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(fs::read(&location).unwrap(), bytes);
    store
        .mark(Path::new("third"), ContentIdentity::of(b"third"), None)
        .unwrap();
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert_eq!(saved.records().len(), 4);
    assert_eq!(
        saved.snapshot(Path::new("first")).unwrap(),
        Some(b"first".to_vec())
    );
}

#[test]
fn two_processes_do_not_lose_marks() {
    let support = tempfile::tempdir().unwrap();
    let first = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let second = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let threads: Vec<_> = [(first, "a"), (second, "b")]
        .into_iter()
        .map(|(mut store, path)| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                store
                    .mark(
                        Path::new(path),
                        ContentIdentity::of(path.as_bytes()),
                        Some(path.as_bytes()),
                    )
                    .unwrap();
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert_eq!(saved.records().len(), 2);
    assert_eq!(saved.snapshot(Path::new("a")).unwrap(), Some(b"a".to_vec()));
    assert_eq!(saved.snapshot(Path::new("b")).unwrap(), Some(b"b".to_vec()));
}

#[test]
fn show_new_without_destination_keeps_pin() {
    let support = tempfile::tempdir().unwrap();
    let store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    let initial = LiveState::new(review(vec![file("b", "before")]), &store);
    let changed = live::merge(
        &initial,
        review(vec![file("b", "after")]),
        &store,
        Some(Path::new("b")),
    );
    let mut departed = live::merge(&changed, review(Vec::new()), &store, Some(Path::new("b")));
    let body = departed.display.files[0].text().unwrap().clone();
    assert_eq!(departed.show_new(Some(Path::new("b"))), None);
    assert!(departed.pill.is_none());
    assert_eq!(
        departed.pinned.unwrap().content.as_deref(),
        Some(b"before".as_slice())
    );
    assert_eq!(
        departed.display.files[0].text().unwrap().rows.len(),
        body.rows.len()
    );
    assert_eq!(
        departed.display.files[0].content.as_deref(),
        Some(b"before".as_slice())
    );
}

#[test]
fn unreadable_index_merges_the_readers_latest_action() {
    use std::os::unix::fs::PermissionsExt;
    let support = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    store
        .mark(Path::new("remove"), ContentIdentity::of(b"remove"), None)
        .unwrap();
    let location = store.location().to_owned();
    fs::set_permissions(&location, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&location).is_ok() {
        fs::set_permissions(&location, fs::Permissions::from_mode(0o644)).unwrap();
        eprintln!("skipping: chmod does not prevent reading the index (root)");
        return;
    }
    assert!(store.unmark(Path::new("remove")).unwrap().is_some());
    store
        .mark(Path::new("same"), ContentIdentity::of(b"first"), None)
        .unwrap();
    store.unmark(Path::new("same")).unwrap();
    store
        .mark(Path::new("same"), ContentIdentity::of(b"latest"), None)
        .unwrap();
    fs::set_permissions(&location, fs::Permissions::from_mode(0o644)).unwrap();
    let mut other = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    other
        .mark(Path::new("other"), ContentIdentity::of(b"other"), None)
        .unwrap();
    other
        .mark(Path::new("same"), ContentIdentity::of(b"external"), None)
        .unwrap();
    store
        .mark(Path::new("last"), ContentIdentity::of(b"last"), None)
        .unwrap();
    let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    assert!(saved.record(Path::new("remove")).is_none());
    assert!(saved.record(Path::new("other")).is_some());
    assert_eq!(
        saved.record(Path::new("same")).unwrap().identity,
        ContentIdentity::of(b"latest").hex()
    );
}

#[test]
fn store_reinitialization_keeps_the_pinned_header() {
    let support = tempfile::tempdir().unwrap();
    let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
    store
        .mark(Path::new("b"), ContentIdentity::of(b"before"), None)
        .unwrap();
    let initial = LiveState::new(review(vec![file("b", "before")]), &store);
    let mut changed = live::merge(
        &initial,
        review(vec![file("b", "after")]),
        &store,
        Some(Path::new("b")),
    );
    store.unmark(Path::new("b")).unwrap();
    changed.rebuild_states(&store);
    assert_eq!(changed.state(Path::new("b")), ReviewState::Pending);
    assert_eq!(changed.shown_state(Path::new("b")), ReviewState::Seen);
}
