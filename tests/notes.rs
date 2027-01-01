mod common;
use astreo::app_state::{CapturedNotes, persist_captured_notes};
use astreo::notes::{
    self, Anchor, IllegalTransition, NoteEvent, NoteState, anchor, export, handoff,
    store::{ApplyReport, NewNote, NoteOp, NoteStore, Persistence, Rejected},
};
use astreo::review::model::{ReviewSet, build_file};
use astreo::workspace::status::ChangeKind;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

fn note(id: u64, path: &str, anchor: Anchor, body: &str) -> NewNote {
    NewNote {
        id,
        path: path.into(),
        anchor,
        body: body.into(),
        at: 100,
    }
}
fn sample() -> NewNote {
    note(
        1,
        "a.rs",
        Anchor::Line {
            number: 2,
            text: "b".into(),
        },
        "Arregla esto",
    )
}
fn legal() -> Vec<(NoteState, NoteEvent, Option<NoteState>)> {
    use NoteEvent::*;
    use NoteState::*;
    vec![
        (Open, Resolve, Some(Resolved)),
        (Resolved, Reopen, Some(Open)),
        (Open, Delete, None),
        (Resolved, Delete, None),
    ]
}
#[test]
fn legal_note_transitions() {
    for (from, event, to) in legal() {
        assert_eq!(notes::transition(from, event), Ok(to));
    }
}
#[test]
fn illegal_note_transitions_are_rejected() {
    for state in [NoteState::Open, NoteState::Resolved] {
        for event in [NoteEvent::Resolve, NoteEvent::Reopen, NoteEvent::Delete] {
            if !legal()
                .iter()
                .any(|(from, candidate, _)| *from == state && *candidate == event)
            {
                assert_eq!(notes::transition(state, event), Err(IllegalTransition));
            }
        }
    }
    assert!(!notes::can_edit(NoteState::Resolved));
}
#[test]
fn note_store_round_trips() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    store.apply_ops(&[
        NoteOp::Add(sample()),
        NoteOp::Add(note(2, "b", Anchor::File, "otra")),
        NoteOp::Apply {
            id: 1,
            event: NoteEvent::Resolve,
            at: 200,
        },
    ]);
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes(), store.notes());
    assert_eq!(loaded.notes()[0].state, NoteState::Resolved);
}
#[test]
fn note_store_writes_only_under_support_dir() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    fs::write(worktree.path().join("keep"), "same").unwrap();
    let before = snapshot(worktree.path());
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    store.apply_ops(&[NoteOp::Add(sample())]);
    assert_eq!(snapshot(worktree.path()), before);
}
#[test]
fn corrupt_note_index_is_set_aside() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    fs::write(store.location(), "{").unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert!(store.notes().is_empty());
    assert!(store.take_notice().is_some());
    assert!(
        fs::read_dir(store.location().parent().unwrap())
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".bad-"))
    );
}
#[test]
fn note_store_ops_apply_in_order() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut first = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let mut second = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    first.apply_ops(&[NoteOp::Add(sample())]);
    second.apply_ops(&[NoteOp::Add(note(1, "b", Anchor::File, "second"))]);
    let second_id = second
        .notes()
        .iter()
        .find(|note| note.path == Path::new("b"))
        .unwrap()
        .id;
    assert_ne!(second_id, 1);
    first.apply_ops(&[NoteOp::Edit {
        id: second_id,
        body: "edited".into(),
        at: 200,
    }]);
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes().len(), 2);
    let first_note = loaded.notes().iter().find(|note| note.id == 1).unwrap();
    let second_note = loaded
        .notes()
        .iter()
        .find(|note| note.id == second_id)
        .unwrap();
    assert_eq!(first_note.body, "Arregla esto");
    assert_eq!(second_note.body, "edited");
    assert_eq!(second_note.updated_at, 200);
}
#[test]
fn prune_removes_notes_of_missing_worktrees() {
    let support = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let missing = parent.path().join("missing");
    fs::create_dir(&missing).unwrap();
    for worktree in [&missing, &parent.path().to_owned()] {
        let mut store = NoteStore::load_in(support.path(), "Astreo", worktree).unwrap();
        store.apply_ops(&[NoteOp::Add(sample())]);
    }
    fs::remove_dir(&missing).unwrap();
    assert_eq!(NoteStore::prune_in(support.path(), "Astreo").unwrap().0, 1);
    assert_eq!(
        NoteStore::load_in(support.path(), "Astreo", parent.path())
            .unwrap()
            .notes()
            .len(),
        1
    );
}
fn resolve(number: usize, text: &str, source: &str) -> anchor::Resolved {
    let file = build_file(
        "a.rs".into(),
        ChangeKind::Modified,
        vec![],
        source.as_bytes().to_vec(),
    )
    .unwrap();
    anchor::resolve(
        &Anchor::Line {
            number,
            text: text.into(),
        },
        &file.text().unwrap().lines,
    )
}
#[test]
fn anchor_follows_moved_line() {
    assert_eq!(
        resolve(3, "b", "x\na\nc\nb\n"),
        anchor::Resolved::Line {
            index: 3,
            number: 4,
            lost: false
        }
    );
}
#[test]
fn anchor_reports_lost_line() {
    assert_eq!(
        resolve(9, "gone", "a\nb\nc\nd\ne\n"),
        anchor::Resolved::Line {
            index: 4,
            number: 5,
            lost: true
        }
    );
}
#[test]
fn anchor_prefers_nearest_duplicate() {
    let mut lines = vec!["x"; 40];
    lines[1] = "}";
    lines[39] = "}";
    assert_eq!(
        resolve(38, "}", &lines.join("\n")),
        anchor::Resolved::Line {
            index: 39,
            number: 40,
            lost: false
        }
    );
}
#[test]
fn composer_anchor_is_last_changed_line_of_section() {
    let file = build_file(
        "a.txt".into(),
        ChangeKind::Modified,
        b"a\nb\nc\n".to_vec(),
        b"a\nnew\nc\n".to_vec(),
    )
    .unwrap();
    assert_eq!(
        anchor::composer_anchor(file.text().unwrap(), 0),
        Some(Anchor::Line {
            number: 2,
            text: "new".into()
        })
    );
}
fn exports() -> Vec<export::ExportNote> {
    vec![export::ExportNote {path: "src/routes/sessions.ts".into(), number: Some(25), lost: false, snippet: Some("    return res.status(401).json({ error: \"Session expired\" });".into()), body: "fix/session-expiry responde `440` a una sesión caducada. Alinea este `401` con esa rama.".into()}, export::ExportNote {path: "assets/logo-old.png".into(), number: None, lost: false, snippet: None, body: "Este PNG sobra; bórralo.".into()}]
}
#[test]
fn review_markdown_matches_format() {
    let expected = "# Notas de revisión\n\nRama `feat/rate-limit` · 2 notas\nAstreo mantiene este archivo al día; lo que cambies aquí se sobrescribe.\n\n## src/routes/sessions.ts · línea 25\n\n```ts\n    return res.status(401).json({ error: \"Session expired\" });\n```\n\nfix/session-expiry responde `440` a una sesión caducada. Alinea este `401` con esa rama.\n\n## assets/logo-old.png · archivo\n\nEste PNG sobra; bórralo.\n";
    assert_eq!(
        export::review_markdown("feat/rate-limit", &exports()).as_deref(),
        Some(expected)
    );
    assert_eq!(
        export::saved_markdown("feat/rate-limit", &exports()).unwrap(),
        expected.replace(
            "Astreo mantiene este archivo al día; lo que cambies aquí se sobrescribe.\n",
            ""
        )
    );
    assert_eq!(export::review_markdown("main", &[]), None);
}
#[test]
fn prompt_matches_format() {
    let notes = exports();
    let one = export::prompt("main", &notes[..1]);
    assert_eq!(
        one,
        format!(
            "Revisé tus cambios en `main` y te dejo 1 nota. Dice el archivo y la línea, con el código que había cuando la escribí. Atiéndela.\n\n{}",
            export::single_note(&notes[0])
        )
    );
    let mut three = notes.clone();
    three.push(notes[0].clone());
    assert_eq!(
        export::prompt("main", &three),
        format!(
            "Revisé tus cambios en `main` y te dejo 3 notas. Cada una dice el archivo y la línea, con el código que había cuando la escribí. Atiéndelas una a una.\n\n{}\n{}\n{}",
            export::single_note(&three[0]),
            export::single_note(&three[1]),
            export::single_note(&three[2])
        )
    );
}
#[test]
fn code_fence_outgrows_backticks_in_line() {
    let mut notes = exports();
    notes[0].snippet = Some("```".into());
    assert!(export::single_note(&notes[0]).contains("````ts\n```\n````"));
}
#[test]
fn handoff_writes_review_and_exclude_once() {
    let repo = common::repository();
    let common = repo.path().join(".git");
    use std::os::unix::fs::MetadataExt;
    let review_path = repo.path().join(".astreo/review.md");
    handoff::sync(repo.path(), &common, Some(&astreo_markdown("text"))).unwrap();
    let first_metadata = fs::metadata(&review_path).unwrap();
    handoff::sync(repo.path(), &common, Some(&astreo_markdown("text"))).unwrap();
    let second_metadata = fs::metadata(&review_path).unwrap();
    assert_eq!(first_metadata.ino(), second_metadata.ino());
    assert_eq!(
        first_metadata.modified().unwrap(),
        second_metadata.modified().unwrap()
    );
    assert_eq!(
        fs::read_to_string(repo.path().join(".astreo/review.md")).unwrap(),
        astreo_markdown("text")
    );
    assert_eq!(
        fs::read_to_string(common.join("info/exclude"))
            .unwrap()
            .lines()
            .filter(|line| *line == ".astreo/")
            .count(),
        1
    );
    assert!(
        astreo::workspace::load(repo.path())
            .unwrap()
            .files
            .is_empty()
    );
}
#[test]
fn handoff_removes_review_when_no_open_notes() {
    let repo = common::repository();
    handoff::sync(
        repo.path(),
        &repo.path().join(".git"),
        Some(&astreo_markdown("text")),
    )
    .unwrap();
    handoff::sync(repo.path(), &repo.path().join(".git"), None).unwrap();
    assert!(!repo.path().join(".astreo").exists());
    assert!(
        fs::read_to_string(repo.path().join(".git/info/exclude"))
            .unwrap()
            .lines()
            .any(|line| line == ".astreo/")
    );
}
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, files)
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().into(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}
#[test]
fn handoff_touches_only_review_file_and_exclude() {
    let repo = common::repository();
    let before = snapshot(repo.path());
    handoff::sync(
        repo.path(),
        &repo.path().join(".git"),
        Some(&astreo_markdown("notes")),
    )
    .unwrap();
    let after = snapshot(repo.path());
    let changes: Vec<_> = after
        .iter()
        .filter(|(path, bytes)| before.get(*path) != Some(*bytes))
        .map(|(path, _)| path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(changes, vec![".astreo/review.md", ".git/info/exclude"]);
    for (path, bytes) in &before {
        if path != Path::new(".git/info/exclude") {
            assert_eq!(after.get(path), Some(bytes));
        }
    }
}
#[test]
fn handoff_refuses_symlinked_astreo_dir() {
    let repo = common::repository();
    let target = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(target.path(), repo.path().join(".astreo")).unwrap();
    assert!(
        handoff::sync(
            repo.path(),
            &repo.path().join(".git"),
            Some(&astreo_markdown("notes"))
        )
        .is_err()
    );
    assert!(snapshot(target.path()).is_empty());
}
#[test]
fn note_navigation_skips_resolved_and_wraps() {
    let files = ["b", "a", "c", "d"]
        .iter()
        .map(|path| build_file((*path).into(), ChangeKind::Added, vec![], b"x\n".to_vec()).unwrap())
        .collect();
    let review = ReviewSet {
        worktree: "/repo".into(),
        repository: "/repo/.git".into(),
        branch: "main".into(),
        head_commit: None,
        comparison: Default::default(),
        files,
        last_change: None,
        notice: None,
    };
    let mut store = NoteStore::memory(Path::new("/repo"), "test");
    for (id, path) in [(1, "b"), (2, "a"), (3, "c"), (4, "d")] {
        store
            .apply(&NoteOp::Add(note(id, path, Anchor::File, "note")))
            .unwrap();
    }
    store
        .apply(&NoteOp::Apply {
            id: 2,
            event: NoteEvent::Resolve,
            at: 200,
        })
        .unwrap();
    assert_eq!(
        export::navigation(&review, store.notes(), Some(1), true),
        Some(3)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), Some(3), false),
        Some(1)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), None, true),
        Some(1)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), None, false),
        Some(4)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), Some(3), true),
        Some(4)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), Some(4), true),
        Some(1)
    );
    assert_eq!(
        export::navigation(&review, store.notes(), Some(1), false),
        Some(4)
    );
}
#[test]
fn single_key_bindings_are_off_while_editing() {
    use gpui::KeyContext;
    let editing = [
        KeyContext::parse("Astreo").unwrap(),
        KeyContext::parse("NoteEditor").unwrap(),
    ];
    let page = [
        KeyContext::parse("Astreo").unwrap(),
        KeyContext::parse("NotesPage").unwrap(),
    ];
    let menu = [
        KeyContext::parse("Astreo").unwrap(),
        KeyContext::parse("Menu").unwrap(),
    ];
    let search = [
        KeyContext::parse("Astreo").unwrap(),
        KeyContext::parse("Menu").unwrap(),
        KeyContext::parse("SearchField").unwrap(),
    ];
    let expected_menu_actions = BTreeSet::from([
        "astreo::MenuUp".to_owned(),
        "astreo::MenuDown".to_owned(),
        "astreo::MenuConfirm".to_owned(),
        "astreo::MenuClose".to_owned(),
    ]);
    let mut menu_actions = BTreeSet::new();
    let mut search_actions = BTreeSet::new();
    let mut inspected = 0;
    let mut page_actions = BTreeSet::new();
    for binding in astreo::app_state::key_bindings() {
        let keys = binding.keystrokes();
        if keys
            .iter()
            .any(|key| key.modifiers().platform || key.modifiers().control)
        {
            continue;
        }
        inspected += 1;
        let predicate = binding.predicate().unwrap();
        assert!(predicate.depth_of(&editing).is_none(), "{keys:?}");
        if predicate.depth_of(&menu).is_some() {
            menu_actions.insert(binding.action().name().to_owned());
        }
        if predicate.depth_of(&search).is_some() {
            search_actions.insert(binding.action().name().to_owned());
        }
        if predicate.depth_of(&page).is_some() {
            page_actions.insert(binding.action().name().to_owned());
            assert!(
                [
                    "astreo::NotesUp",
                    "astreo::NotesDown",
                    "astreo::OpenNote",
                    "astreo::CloseNotes"
                ]
                .contains(&binding.action().name())
            );
        }
    }
    assert_eq!(menu_actions, expected_menu_actions);
    assert_eq!(search_actions, expected_menu_actions);
    assert!(inspected > 0);
    assert_eq!(
        page_actions,
        BTreeSet::from([
            "astreo::NotesUp".to_owned(),
            "astreo::NotesDown".to_owned(),
            "astreo::OpenNote".to_owned(),
            "astreo::CloseNotes".to_owned(),
        ])
    );
}
#[test]
fn search_field_leaves_menu_keys() {
    use astreo::ui::note_editor::{key_bindings, search_key_bindings};
    use gpui::{KeyContext, Keystroke};

    let search_context = [KeyContext::parse("SearchField").unwrap()];
    let note_context = [KeyContext::parse("NoteEditor").unwrap()];
    let menu_keys = [
        "up",
        "down",
        "enter",
        "shift-enter",
        "escape",
        "shift-up",
        "shift-down",
    ];
    let search_bindings = search_key_bindings();
    for binding in &search_bindings {
        let predicate = binding.predicate().unwrap();
        assert!(predicate.depth_of(&search_context).is_some());
        assert!(predicate.depth_of(&note_context).is_none());
        for key in menu_keys {
            let keystroke = Keystroke::parse(key).unwrap();
            assert_eq!(binding.match_keystrokes(&[keystroke]), None, "{key}");
        }
    }
    for binding in key_bindings() {
        let is_menu_key = menu_keys
            .iter()
            .any(|key| binding.match_keystrokes(&[Keystroke::parse(key).unwrap()]) == Some(false));
        if is_menu_key {
            continue;
        }
        assert!(search_bindings.iter().any(|search| {
            search.keystrokes() == binding.keystrokes()
                && search.action().name() == binding.action().name()
        }));
    }
}

#[test]
fn note_store_retries_unsaved_operations_without_losing_them() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let directory = store.location().parent().unwrap().to_owned();
    fs::remove_dir_all(&directory).unwrap();
    fs::write(&directory, "blocked").unwrap();
    fs::create_dir(worktree.path().join(".astreo")).unwrap();
    fs::write(worktree.path().join(".astreo/review.md"), "previous notes").unwrap();
    let report = store.apply_ops(&[NoteOp::Add(sample())]);
    assert!(report.one_shot.is_none());
    let status = report.status.unwrap();
    assert!(status.contains("Notas en memoria"));
    assert!(status.contains(" · .astreo/review.md puede estar desactualizado"));
    assert_eq!(
        store.apply_ops(&[]).status.as_deref(),
        Some(status.as_str())
    );
    assert!(matches!(store.persistence(), Persistence::Memory(_)));
    assert_eq!(store.notes().len(), 1);
    fs::remove_file(&directory).unwrap();
    store.apply_ops(&[NoteOp::Edit {
        id: 1,
        body: "retained".into(),
        at: 300,
    }]);
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes().len(), 1);
    assert_eq!(loaded.notes()[0].body, "retained");
}
#[test]
fn note_store_rejects_edits_to_resolved_notes() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    store.apply_ops(&[
        NoteOp::Add(sample()),
        NoteOp::Apply {
            id: 1,
            event: NoteEvent::Resolve,
            at: 200,
        },
    ]);
    assert!(
        store
            .apply_ops(&[NoteOp::Edit {
                id: 1,
                body: "forbidden".into(),
                at: 300
            }])
            .one_shot
            .is_some()
    );
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes()[0].body, "Arregla esto");
}
#[test]
fn handoff_refuses_symlinked_review_and_preserves_other_files() {
    let repo = common::repository();
    let target = tempfile::NamedTempFile::new().unwrap();
    fs::write(target.path(), "untouched").unwrap();
    fs::create_dir(repo.path().join(".astreo")).unwrap();
    std::os::unix::fs::symlink(target.path(), repo.path().join(".astreo/review.md")).unwrap();
    for markdown in [Some("notes"), None] {
        assert!(handoff::sync(repo.path(), &repo.path().join(".git"), markdown).is_err());
    }
    assert_eq!(fs::read_to_string(target.path()).unwrap(), "untouched");
}
#[test]
fn export_orders_open_notes_and_uses_latest_anchors() {
    let files = ["b.rs", "a.rs"]
        .iter()
        .map(|path| {
            build_file(
                (*path).into(),
                ChangeKind::Added,
                vec![],
                b"x\na\nb\n".to_vec(),
            )
            .unwrap()
        })
        .collect();
    let review = ReviewSet {
        worktree: "/repo".into(),
        repository: "/repo/.git".into(),
        branch: "main".into(),
        head_commit: None,
        comparison: Default::default(),
        files,
        last_change: None,
        notice: None,
    };
    let mut store = NoteStore::memory(Path::new("/repo"), "test");
    for note in [
        note(1, "a.rs", Anchor::File, "a"),
        note(2, "b.rs", Anchor::File, "file"),
        note(
            3,
            "b.rs",
            Anchor::Line {
                number: 2,
                text: "b".into(),
            },
            "line",
        ),
        note(4, "old.rs", Anchor::File, "old"),
        note(5, "a.rs", Anchor::File, "resolved"),
    ] {
        store.apply(&NoteOp::Add(note)).unwrap();
    }
    store
        .apply(&NoteOp::Apply {
            id: 5,
            event: NoteEvent::Resolve,
            at: 200,
        })
        .unwrap();
    let exported = export::export_notes(&review, store.notes());
    assert_eq!(
        exported
            .iter()
            .map(|note| note.body.as_str())
            .collect::<Vec<_>>(),
        ["file", "line", "a", "old"]
    );
    assert_eq!(exported[1].number, Some(3));
    assert_eq!(
        store.notes()[2].anchor,
        Anchor::Line {
            number: 2,
            text: "b".into()
        }
    );
}
#[test]
fn saved_markdown_preserves_notice_text_inside_a_note() {
    let mut notes = exports();
    notes[0].body = "Astreo mantiene este archivo al día; lo que cambies aquí se sobrescribe.\nNo borres esta frase.".into();
    let saved = export::saved_markdown("main", &notes).unwrap();
    assert!(saved.contains(&notes[0].body));
    assert_eq!(
        saved
            .matches("Astreo mantiene este archivo al día;")
            .count(),
        1
    );
}
#[test]
fn handoff_keeps_existing_exclusion_spellings_and_unrelated_astreo_files() {
    for exclusion in [".astreo/", "/.astreo/", ".astreo", "/.astreo"] {
        let repo = common::repository();
        let common = repo.path().join(".git");
        fs::write(common.join("info/exclude"), format!("{exclusion}\n")).unwrap();
        handoff::sync(repo.path(), &common, Some(&astreo_markdown("notes"))).unwrap();
        fs::write(repo.path().join(".astreo/keep"), "unchanged").unwrap();
        handoff::sync(repo.path(), &common, None).unwrap();
        assert_eq!(
            fs::read_to_string(common.join("info/exclude")).unwrap(),
            format!("{exclusion}\n")
        );
        assert_eq!(
            fs::read_to_string(repo.path().join(".astreo/keep")).unwrap(),
            "unchanged"
        );
    }
}
#[test]
fn editor_actions_use_grapheme_boundaries() {
    use astreo::ui::note_editor::EditorText;
    enum Action {
        Backspace,
        Left,
        Right,
        Delete,
    }
    for (initial, steps) in [
        ("cafe\u{301}", vec![(Action::Backspace, "caf", 3..3)]),
        ("👍🏽", vec![(Action::Backspace, "", 0..0)]),
        (
            "a👍🏽e\u{301}",
            vec![
                (Action::Left, "a👍🏽e\u{301}", 9..9),
                (Action::Left, "a👍🏽e\u{301}", 1..1),
                (Action::Right, "a👍🏽e\u{301}", 9..9),
                (Action::Delete, "a👍🏽", 9..9),
            ],
        ),
    ] {
        let mut editor = EditorText::new(initial.into());
        for (action, expected_text, expected_selection) in steps {
            match action {
                Action::Backspace => editor.backspace(),
                Action::Left => editor.left(),
                Action::Right => editor.right(),
                Action::Delete => editor.delete(),
            }
            assert_eq!(editor.text(), expected_text);
            assert_eq!(editor.selection(), expected_selection);
        }
    }
}

#[test]
fn editor_index_snaps_to_char_boundary() {
    use astreo::ui::note_editor::floor_char_boundary;
    for (index, expected) in [(0, 0), (1, 1), (2, 1), (3, 3), (99, 4)] {
        assert_eq!(floor_char_boundary("añb", index), expected);
    }
}

#[test]
fn saved_markdown_writes_only_the_chosen_markdown_file() {
    let directory = tempfile::tempdir().unwrap();
    let keep = directory.path().join("keep.rs");
    fs::write(&keep, "unchanged").unwrap();
    assert!(handoff::save_markdown(&keep, "notes").is_err());
    let selected = directory.path().join("notas.md");
    handoff::save_markdown(&selected, "notes\n").unwrap();
    assert_eq!(fs::read_to_string(&selected).unwrap(), "notes\n");
    assert_eq!(fs::read_to_string(&keep).unwrap(), "unchanged");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn note_store_skips_illegal_ops_and_keeps_saving() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut first = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let mut second = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(
        first.apply_ops(&[
            NoteOp::Add(sample()),
            NoteOp::Add(note(2, "b.rs", Anchor::File, "second")),
        ]),
        ApplyReport::default()
    );
    assert_eq!(
        second.apply_ops(&[NoteOp::Apply {
            id: 1,
            event: NoteEvent::Resolve,
            at: 201,
        }]),
        ApplyReport::default()
    );
    let notice = first
        .apply_ops(&[
            NoteOp::Apply {
                id: 1,
                event: NoteEvent::Resolve,
                at: 202,
            },
            NoteOp::Edit {
                id: 2,
                body: "edited".into(),
                at: 203,
            },
        ])
        .one_shot
        .unwrap();
    assert!(notice.contains("Transición de nota no permitida"));
    assert_eq!(first.persistence(), &Persistence::Disk);
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes()[0].state, NoteState::Resolved);
    assert_eq!(loaded.notes()[0].updated_at, 201);
    assert_eq!(loaded.notes()[1].body, "edited");
    assert_eq!(
        first.apply_ops(&[NoteOp::Edit {
            id: 2,
            body: "later".into(),
            at: 204,
        }]),
        ApplyReport::default()
    );
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes()[1].body, "later");
    assert_eq!(loaded.notes()[1].updated_at, 204);
}

#[test]
fn empty_apply_does_not_create_index() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(store.apply_ops(&[]), ApplyReport::default());
    assert!(!store.location().exists());
    store.apply_ops(&[NoteOp::Add(sample())]);
    let before = fs::metadata(store.location()).unwrap().modified().unwrap();
    assert_eq!(store.apply_ops(&[]), ApplyReport::default());
    assert_eq!(
        fs::metadata(store.location()).unwrap().modified().unwrap(),
        before
    );
}

#[test]
fn corrupt_note_index_notice_survives_first_sync() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    fs::write(store.location(), "{").unwrap();
    let mut loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert!(
        loaded
            .apply_ops(&[])
            .one_shot
            .unwrap()
            .contains("No se pudieron leer tus notas")
    );
    assert_eq!(loaded.apply_ops(&[]), ApplyReport::default());
    assert_eq!(loaded.take_notice(), None);
}

#[test]
fn note_store_rejects_bad_input() {
    let mut store = NoteStore::memory(Path::new("/repo"), "test");
    store.apply(&NoteOp::Add(sample())).unwrap();
    let original = store.notes().to_vec();
    for path in ["a/../../x", ""] {
        assert_eq!(
            store.apply(&NoteOp::Add(note(2, path, Anchor::File, "body"))),
            Err(Rejected::InvalidPath)
        );
        assert_eq!(store.notes(), original.as_slice());
    }
    for (operation, expected) in [
        (
            NoteOp::Add(note(2, "a.rs", Anchor::File, "  \n")),
            Rejected::EmptyBody,
        ),
        (
            NoteOp::Add(note(2, "../x", Anchor::File, "body")),
            Rejected::InvalidPath,
        ),
        (
            NoteOp::Add(note(2, "/abs", Anchor::File, "body")),
            Rejected::InvalidPath,
        ),
        (
            NoteOp::Edit {
                id: 1,
                body: " ".into(),
                at: 200,
            },
            Rejected::EmptyBody,
        ),
    ] {
        assert_eq!(store.apply(&operation), Err(expected));
        assert_eq!(store.notes(), original.as_slice());
    }
}

#[test]
fn note_store_skips_missing_notes_and_edits_from_another_window() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut first = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    first.apply_ops(&[NoteOp::Add(sample())]);
    let mut second = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    second.apply_ops(&[NoteOp::Apply {
        id: 1,
        event: NoteEvent::Resolve,
        at: 200,
    }]);
    assert!(
        first
            .apply_ops(&[NoteOp::Edit {
                id: 1,
                body: "stale".into(),
                at: 201,
            }])
            .one_shot
            .unwrap()
            .contains("Solo se pueden editar notas abiertas")
    );
    second.apply_ops(&[NoteOp::Apply {
        id: 1,
        event: NoteEvent::Delete,
        at: 202,
    }]);
    let notice = first
        .apply_ops(&[
            NoteOp::Edit {
                id: 1,
                body: "missing".into(),
                at: 203,
            },
            NoteOp::Apply {
                id: 1,
                event: NoteEvent::Delete,
                at: 204,
            },
            NoteOp::Add(note(2, "b.rs", Anchor::File, "new")),
        ])
        .one_shot
        .unwrap();
    assert!(notice.contains("Una nota ya no existe; no se aplicó el cambio"));
    assert_eq!(first.persistence(), &Persistence::Disk);
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes().len(), 1);
    assert_eq!(loaded.notes()[0].id, 2);
}

#[test]
fn review_markdown_marks_lost_lines() {
    let exported = export::ExportNote {
        path: "a.ts".into(),
        number: Some(5),
        lost: true,
        snippet: Some("gone".into()),
        body: "Fix".into(),
    };
    let markdown = export::review_markdown("main", &[exported]).unwrap();
    assert!(markdown.contains("## a.ts · línea 5 (la línea cambió)\n"));
    assert_eq!(markdown.matches("(la línea cambió)").count(), 1);
    let review = navigation_review(&["a.ts"], "a\nb\nc\nd\ne\n");
    let lost_note = note(
        1,
        "a.ts",
        Anchor::Line {
            number: 9,
            text: "gone".into(),
        },
        "Fix",
    );
    let mut store = NoteStore::memory(Path::new("/repo"), "test");
    store.apply(&NoteOp::Add(lost_note)).unwrap();
    let exported = export::export_notes(&review, store.notes());
    assert!(exported[0].lost);
    assert_eq!(exported[0].number, Some(5));
}

#[test]
fn export_sanitizes_paths_extensions_and_branch() {
    let mut exported = export::ExportNote {
        path: "a\nb.ts".into(),
        number: Some(1),
        lost: false,
        snippet: Some("code".into()),
        body: "Fix".into(),
    };
    let text = export::single_note(&exported);
    assert!(text.starts_with("## a\u{fffd}b.ts · línea 1\n"));
    exported.path = "a.ts".into();
    assert!(export::single_note(&exported).contains("\n```ts\ncode\n```\n"));
    exported.path = "bad.t`s".into();
    assert!(export::single_note(&exported).contains("\n```\ncode\n```\n"));
    let markdown = export::review_markdown("feat/`branch\n", &[exported.clone()]).unwrap();
    assert!(markdown.contains("Rama ``feat/`branch\u{fffd}`` ·"));
    assert!(export::prompt("`branch`", &[exported.clone()]).contains("en `` `branch` `` y"));
    assert!(
        export::review_markdown("main", &[exported])
            .unwrap()
            .contains("Rama `main` ·")
    );
}

#[test]
fn handoff_cleans_leftover_temp_files() {
    let repo = common::repository();
    let directory = repo.path().join(".astreo");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join(".review.md.1.2.tmp"), "leftover").unwrap();
    handoff::sync(repo.path(), &repo.path().join(".git"), None).unwrap();
    assert!(!directory.exists());
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join(".review.md.1.2.tmp"), "leftover").unwrap();
    let keep = directory.join(".review.md.keep");
    fs::write(&keep, "keep").unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), "outside").unwrap();
    let link = directory.join(".review.md.9.tmp");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    handoff::sync(repo.path(), &repo.path().join(".git"), None).unwrap();
    assert!(directory.is_dir());
    assert!(!directory.join(".review.md.1.2.tmp").exists());
    assert_eq!(fs::read_to_string(keep).unwrap(), "keep");
    assert!(fs::symlink_metadata(link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(outside.path()).unwrap(), "outside");
}

fn navigation_review(paths: &[&str], source: &str) -> ReviewSet {
    ReviewSet {
        worktree: "/repo".into(),
        repository: "/repo/.git".into(),
        branch: "main".into(),
        head_commit: None,
        comparison: Default::default(),
        last_change: None,
        notice: None,
        files: paths
            .iter()
            .map(|path| {
                build_file(
                    (*path).into(),
                    ChangeKind::Added,
                    vec![],
                    source.as_bytes().to_vec(),
                )
                .unwrap()
            })
            .collect(),
    }
}

#[test]
fn note_navigation_continues_after_resolving_current() {
    let review = navigation_review(&["b"], "one\ntwo\nthree\n");
    let mut store = NoteStore::memory(Path::new("/repo"), "test");
    for (id, text) in [(1, "one"), (2, "two"), (3, "three")] {
        store
            .apply(&NoteOp::Add(NewNote {
                id,
                path: "b".into(),
                anchor: Anchor::Line {
                    number: id as usize,
                    text: text.into(),
                },
                body: "Fix".into(),
                at: 100,
            }))
            .unwrap();
    }
    let previous = anchor::ordering_key(&review, &store.notes()[1]);
    store
        .apply(&NoteOp::Apply {
            id: 2,
            event: NoteEvent::Resolve,
            at: 200,
        })
        .unwrap();
    assert_eq!(
        anchor::navigation(&review, store.notes(), Some(2), true),
        Some(3)
    );
    assert_eq!(
        anchor::navigation_from_position(&review, store.notes(), None, Some(&previous), true),
        Some(3)
    );
    store
        .apply(&NoteOp::Apply {
            id: 2,
            event: NoteEvent::Delete,
            at: 300,
        })
        .unwrap();
    assert_eq!(
        anchor::navigation_from_position(&review, store.notes(), None, Some(&previous), true),
        Some(3)
    );
    assert_eq!(
        anchor::navigation_from_position(&review, store.notes(), None, Some(&previous), false),
        Some(1)
    );
}

#[test]
fn handoff_preserves_foreign_review_file() {
    let worktree = tempfile::tempdir().unwrap();
    let common = worktree.path().join(".git");
    fs::create_dir(&common).unwrap();
    fs::create_dir_all(worktree.path().join(".astreo")).unwrap();
    let review = worktree.path().join(".astreo/review.md");
    for bytes in [b"mis notas\n".as_slice(), &[0xff, 0xfe]] {
        fs::write(&review, bytes).unwrap();
        assert_eq!(
            handoff::sync(worktree.path(), &common, Some("new notes")).unwrap(),
            handoff::HandoffOutcome::Foreign
        );
        assert_eq!(fs::read(&review).unwrap(), bytes);
        assert_eq!(
            handoff::sync(worktree.path(), &common, None).unwrap(),
            handoff::HandoffOutcome::Foreign
        );
        assert_eq!(fs::read(&review).unwrap(), bytes);
        assert!(!common.join("info/exclude").exists());
    }
}

#[test]
fn note_add_is_idempotent_on_replay() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut original = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let mut stale = original.clone();
    original.apply_ops(&[NoteOp::Add(sample())]);
    assert_eq!(
        stale.apply_ops(&[NoteOp::Add(sample())]),
        ApplyReport::default()
    );
    let loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(loaded.notes(), original.notes());
}

#[test]
fn prune_keeps_notes_when_volume_is_missing() {
    let support = tempfile::tempdir().unwrap();
    let volume = tempfile::tempdir().unwrap();
    let worktree = volume.path().join("missing-volume/repo");
    let mut store = NoteStore::load_in(support.path(), "Astreo", &worktree).unwrap();
    store.apply_ops(&[NoteOp::Add(sample())]);
    assert_eq!(
        NoteStore::prune_in(support.path(), "Astreo").unwrap(),
        (0, vec![])
    );
    assert!(store.location().exists());
}

fn astreo_markdown(body: &str) -> String {
    format!(
        "# Notas de revisión\n\nRama `main`\nAstreo mantiene este archivo al día; lo que cambies aquí se sobrescribe.\n\n{body}\n"
    )
}

#[test]
fn handoff_rewrites_own_review_even_when_hand_edited() {
    let repo = common::repository();
    let common = repo.path().join(".git");
    let original = astreo_markdown("original");
    handoff::sync(repo.path(), &common, Some(&original)).unwrap();
    let path = repo.path().join(".astreo/review.md");
    fs::write(&path, format!("{original}editado a mano\n")).unwrap();
    let replacement = astreo_markdown("nuevo");
    assert_eq!(
        handoff::sync(repo.path(), &common, Some(&replacement)).unwrap(),
        handoff::HandoffOutcome::Written
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), replacement);
    assert_eq!(
        handoff::sync(repo.path(), &common, Some(&replacement)).unwrap(),
        handoff::HandoffOutcome::Unchanged
    );
    assert_eq!(
        handoff::sync(repo.path(), &common, None).unwrap(),
        handoff::HandoffOutcome::Removed
    );
    assert_eq!(
        handoff::sync(repo.path(), &common, None).unwrap(),
        handoff::HandoffOutcome::Absent
    );
}

#[test]
fn is_astreo_review_requires_title_and_marker() {
    let rendered = export::review_markdown(
        "main",
        &[export::ExportNote {
            path: "a.rs".into(),
            number: None,
            lost: false,
            snippet: None,
            body: "fix".into(),
        }],
    )
    .unwrap();
    let marker_on_fifth = format!(
        "{}\n\n\n\n{}\n",
        export::REVIEW_TITLE,
        export::REVIEW_MARKER
    );
    let marker_on_sixth = format!(
        "{}\n\n\n\n\n{}\n",
        export::REVIEW_TITLE,
        export::REVIEW_MARKER
    );
    for (bytes, expected) in [
        (rendered.as_bytes(), true),
        (marker_on_fifth.as_bytes(), true),
        (marker_on_sixth.as_bytes(), false),
        ("# Notas de revisión\n".as_bytes(), false),
        (b"# Notas de revisi\xc3\xb3n\n\n\n\n\n\nAstreo mantiene este archivo al d\xc3\xada; lo que cambies aqu\xc3\xad se sobrescribe.\n", false),
        (b"\xff\xfe", false),
        (b"other title\nAstreo mantiene este archivo al d\xc3\xada; lo que cambies aqu\xc3\xad se sobrescribe.\n", false),
    ] {
        assert_eq!(export::is_astreo_review(bytes), expected);
    }
}

fn reload_unsaved_notes(storage_recovers: bool) {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut original = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let directory = original.location().parent().unwrap().to_owned();
    fs::remove_dir_all(&directory).unwrap();
    fs::write(&directory, "blocked").unwrap();
    original.apply_ops(&[NoteOp::Add(sample())]);
    assert!(matches!(original.persistence(), Persistence::Memory(_)));
    let mut review = navigation_review(&[], "");
    review.worktree = worktree.path().into();
    review.repository = worktree.path().join(".git");
    fs::create_dir(&review.repository).unwrap();
    let captured = CapturedNotes {
        review: review.clone(),
        store: original.clone(),
        queued: vec![],
    };
    if storage_recovers {
        fs::remove_file(&directory).unwrap();
    }
    let mut reloaded = NoteStore::load_in(support.path(), "Astreo", worktree.path())
        .unwrap_or_else(|error| NoteStore::memory(worktree.path(), error));
    let result = persist_captured_notes(captured, Some((&review, &mut reloaded)));
    assert!(result.notices.is_empty());
    let outcome = result.outcome.unwrap();
    assert_eq!(reloaded.notes(), original.notes());
    if storage_recovers {
        assert_eq!(reloaded.persistence(), &Persistence::Disk);
        assert!(reloaded.pending_ops().is_empty());
        assert!(outcome.one_shot.is_none());
        assert!(outcome.status.is_none());
        let disk = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        assert_eq!(disk.notes(), original.notes());
    } else {
        assert!(matches!(reloaded.persistence(), Persistence::Memory(_)));
        assert_eq!(reloaded.pending_ops().len(), 1);
        assert!(outcome.status.unwrap().contains("Notas en memoria"));
    }
}

#[test]
fn reload_reapplies_unsaved_notes_when_storage_recovers() {
    reload_unsaved_notes(true);
}

#[test]
fn reload_keeps_unsaved_notes_while_storage_fails() {
    reload_unsaved_notes(false);
}

#[test]
fn handoff_compares_contents_beyond_ownership_prefix() {
    let repo = common::repository();
    let common = repo.path().join(".git");
    let large = astreo_markdown(&"x".repeat(1024 * 1024));
    handoff::sync(repo.path(), &common, Some(&large)).unwrap();
    assert_eq!(
        handoff::sync(repo.path(), &common, Some(&large)).unwrap(),
        handoff::HandoffOutcome::Unchanged
    );
    let prefix = &large[..1024 * 1024];
    assert_eq!(
        handoff::sync(repo.path(), &common, Some(prefix)).unwrap(),
        handoff::HandoffOutcome::Written
    );
    assert_eq!(
        fs::read_to_string(repo.path().join(".astreo/review.md")).unwrap(),
        prefix
    );
}

#[test]
fn replayed_add_then_edit_keeps_one_note() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let operations = [
        NoteOp::Add(note(1, "p", Anchor::File, "x")),
        NoteOp::Edit {
            id: 1,
            body: "y".into(),
            at: 200,
        },
    ];
    assert_eq!(store.apply_ops(&operations), ApplyReport::default());
    assert_eq!(store.apply_ops(&operations), ApplyReport::default());
    let disk = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(disk.notes().len(), 1);
    assert_eq!(disk.notes()[0].id, 1);
    assert_eq!(disk.notes()[0].body, "y");
}

#[test]
fn add_with_reused_id_and_different_content_gets_new_id() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    store.apply_ops(&[NoteOp::Add(note(1, "p", Anchor::File, "x"))]);
    store.apply_ops(&[NoteOp::Add(note(1, "q", Anchor::File, "x"))]);
    let disk = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_eq!(disk.notes().len(), 2);
    assert_eq!(disk.notes()[0].id, 1);
    assert_ne!(disk.notes()[1].id, 1);
    assert_eq!(disk.notes()[1].path, Path::new("q"));
}

#[test]
fn is_astreo_review_accepts_a_prefix_cut_inside_a_character() {
    let rendered = astreo_markdown("á");
    let boundary = rendered.rfind('á').unwrap() + 1;
    assert!(export::is_astreo_review(&rendered.as_bytes()[..boundary]));
    let mut invalid = format!("{rendered}body").into_bytes();
    invalid.push(0xff);
    assert!(!export::is_astreo_review(&invalid));
}

#[test]
fn handoff_refuses_review_fifo() {
    use std::os::unix::fs::FileTypeExt;
    let worktree = tempfile::tempdir().unwrap();
    let common = tempfile::tempdir().unwrap();
    fs::create_dir(worktree.path().join(".astreo")).unwrap();
    let review = worktree.path().join(".astreo/review.md");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&review)
            .status()
            .unwrap()
            .success()
    );
    let worktree_path = worktree.path().to_owned();
    let common_path = common.path().to_owned();
    let (sender, receiver) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        sender
            .send(handoff::sync(
                &worktree_path,
                &common_path,
                Some(&astreo_markdown("fix")),
            ))
            .unwrap();
    });
    assert!(
        receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("FIFO open blocked")
            .is_err()
    );
    worker.join().unwrap();
    assert!(fs::symlink_metadata(review).unwrap().file_type().is_fifo());
    assert!(!common.path().join("info").exists());
}

#[test]
fn prune_keeps_index_and_warns_when_worktree_lookup_fails() {
    let support = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let worktree = parent.path().join("loop");
    std::os::unix::fs::symlink(&worktree, &worktree).unwrap();
    let mut store = NoteStore::load_in(support.path(), "Astreo", &worktree).unwrap();
    store.apply_ops(&[NoteOp::Add(sample())]);
    let (removed, warnings) = NoteStore::prune_in(support.path(), "Astreo").unwrap();
    assert_eq!(removed, 0);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("Notas:"));
    assert!(store.location().exists());
}

fn captured_with_pending_and_queue(support: &Path, worktree: &Path) -> CapturedNotes {
    let mut store = NoteStore::load_in(support, "Astreo", worktree).unwrap();
    let directory = store.location().parent().unwrap().to_owned();
    fs::remove_dir_all(&directory).unwrap();
    fs::write(&directory, "blocked").unwrap();
    store.apply_ops(&[NoteOp::Add(note(1, "x.rs", Anchor::File, "x"))]);
    assert_eq!(store.pending_ops().len(), 1);
    fs::remove_file(&directory).unwrap();
    let mut review = navigation_review(&[], "");
    review.worktree = worktree.into();
    review.repository = worktree.join(".git");
    fs::create_dir(&review.repository).unwrap();
    CapturedNotes {
        review,
        store,
        queued: vec![NoteOp::Add(note(2, "y.rs", Anchor::File, "y"))],
    }
}

fn assert_captured_notes_saved(store: &NoteStore) {
    assert_eq!(store.persistence(), &Persistence::Disk);
    assert!(store.pending_ops().is_empty());
    assert_eq!(store.notes().len(), 2);
    assert_eq!(store.notes()[0].id, 1);
    assert_eq!(store.notes()[0].body, "x");
    assert_eq!(store.notes()[1].id, 2);
    assert_eq!(store.notes()[1].body, "y");
}

#[test]
fn persist_captured_notes_same_worktree_reapplies() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let captured = captured_with_pending_and_queue(support.path(), worktree.path());
    let review = captured.review.clone();
    let mut loaded = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    let result = persist_captured_notes(captured, Some((&review, &mut loaded)));
    assert!(result.notices.is_empty());
    let outcome = result.outcome.unwrap();
    assert!(outcome.one_shot.is_none());
    assert!(outcome.status.is_none());
    assert_captured_notes_saved(&loaded);
    let disk = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_captured_notes_saved(&disk);
}

#[test]
fn persist_captured_notes_different_worktree_saves_old() {
    let support = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    let captured = captured_with_pending_and_queue(support.path(), old.path());
    let mut review = navigation_review(&[], "");
    review.worktree = new.path().into();
    let mut loaded = NoteStore::load_in(support.path(), "Astreo", new.path()).unwrap();
    loaded.apply_ops(&[NoteOp::Add(note(3, "z.rs", Anchor::File, "z"))]);
    let before = loaded.notes().to_vec();
    let result = persist_captured_notes(captured, Some((&review, &mut loaded)));
    assert!(result.outcome.is_none());
    assert!(result.notices.is_empty());
    assert_eq!(loaded.notes(), before);
    let disk = NoteStore::load_in(support.path(), "Astreo", old.path()).unwrap();
    assert_captured_notes_saved(&disk);
    let new_disk = NoteStore::load_in(support.path(), "Astreo", new.path()).unwrap();
    assert_eq!(new_disk.notes(), before);
}

#[test]
fn persist_captured_notes_failed_load_saves_old() {
    let support = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let captured = captured_with_pending_and_queue(support.path(), worktree.path());
    let result = persist_captured_notes(captured, None);
    assert!(result.outcome.is_none());
    assert!(result.notices.is_empty());
    let disk = NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
    assert_captured_notes_saved(&disk);
}
