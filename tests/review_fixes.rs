use astreo::review::{
    diff::{LineKind, diff_lines},
    sections::sections_for,
};
use std::path::Path;

#[test]
fn sections_keep_adjacent_definitions_apart() {
    let old = "function register() {\n  const first = 1;\n  const second = 2;\n  const third = 3;\n  const fourth = 4;\n  const fifth = 5;\n  const sixth = 6;\n  const seventh = 7;\n  const eighth = 8;\n  const ninth = 9;\n  const tenth = 10;\n  const valid = false;\n  const token = \"value\";\n  return token;\n}\n";
    let new = format!(
        "{}\nfunction parseBearer() {{\n  const header = \"Bearer token\";\n  const value = header;\n  return value;\n}}\n",
        old.replace("valid = false", "valid = true")
    );
    let sections = sections_for(Path::new("file.ts"), &new, &diff_lines(old, &new)).unwrap();
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].title, "register()");
    assert_eq!(sections[0].caption, "Líneas 1–15");
    assert_eq!(sections[1].title, "parseBearer()");
    assert_eq!(sections[1].range, 15..21);
    assert_eq!(sections[1].caption, "Nueva · líneas 16–21");
}

#[test]
fn nested_definitions_merge_into_outer() {
    let old = "class Account {\n  enabled = false;\n  register() {\n    return 1;\n  }\n}\n";
    let new = old.replace("false", "true").replace("return 1", "return 2");
    let sections = sections_for(Path::new("file.ts"), &new, &diff_lines(old, &new)).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].title, "Account");
    assert_eq!(sections[0].range, 0..6);
}

#[test]
fn dissimilar_replacement_stays_added() {
    let diff = diff_lines(
        "if (!token) return res.status(401).end();\n",
        "if (!token) {\n",
    );
    assert_eq!(diff.lines[0].kind, LineKind::Added);
    assert_eq!(
        diff.lines[0].ghosts[0].text,
        "if (!token) return res.status(401).end();"
    );
}

#[test]
fn modified_line_ghost_is_the_changed_fragment() {
    let cases = [
        (
            "const token = req.headers.authorization?.split(\" \")[1];\n",
            "const token = parseBearer(req.headers.authorization);\n",
            "req.headers.authorization?.split(\" \")[1]",
            "const token = ",
        ),
        (
            "return res.status(401).end();\n",
            "return res.status(401).json({ error: \"Session expired\" });\n",
            "end()",
            "return res.status(401).",
        ),
    ];
    for (old, new, expected_fragment, expected_prefix) in cases {
        let diff = diff_lines(old, new);
        let line = &diff.lines[0];
        assert_eq!(line.kind, LineKind::Modified);
        assert!(line.ghosts.is_empty());
        let fragment = line.ghost_fragment.as_ref().unwrap();
        assert_eq!(fragment.text, expected_fragment);
        assert_eq!(&line.text[..fragment.start], expected_prefix);
    }
}

#[test]
fn lone_carriage_return_does_not_panic() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    let file = build_file(
        "file.txt".into(),
        ChangeKind::Modified,
        b"a\rb\nc\n".to_vec(),
        b"a\rB\nc\n".to_vec(),
    )
    .unwrap();
    assert_eq!(file.text().unwrap().lines.len(), 3);
    assert_eq!(file.text().unwrap().lines[1].text, "B");
    assert_eq!(file.text().unwrap().lines[1].kind, LineKind::Added);
    assert_eq!(file.text().unwrap().old_lines[1].text, "b");
    assert_eq!(
        file.text()
            .unwrap()
            .old_lines
            .iter()
            .map(|line| line.removed)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
}

#[test]
fn tree_sitter_definitions_follow_carriage_return_byte_offsets() {
    let old = "const value = 1;\rfunction first() { return 1; }\rfunction second() { return 1; }\n";
    let new = old.replace("second() { return 1", "second() { return 2");
    let sections = sections_for(Path::new("file.ts"), &new, &diff_lines(old, &new)).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].title, "second()");
    assert_eq!(sections[0].range, 2..3);
}

#[test]
fn unsupported_sections_do_not_repeat_the_line_range() {
    let new = "first: 1\nsecond: 3\n";
    let sections = sections_for(
        Path::new("file.yaml"),
        new,
        &diff_lines("first: 1\nsecond: 2\n", new),
    )
    .unwrap();
    assert_eq!(sections[0].title, "Líneas 1–2");
    assert!(sections[0].caption.is_empty());
    let added = sections_for(Path::new("file.yaml"), new, &diff_lines("", new)).unwrap();
    assert_eq!(added[0].caption, "Nueva");
}

#[test]
fn previous_version_marks_removed_lines() {
    use astreo::{
        review::model::{Row, build_file},
        workspace::status::ChangeKind,
    };
    let file = build_file(
        "file.txt".into(),
        ChangeKind::Modified,
        b"same\nold value\nkeep\ndelete\nnext\nlast\n".to_vec(),
        b"same\nnew value\nkeep\nnext\n".to_vec(),
    )
    .unwrap();
    assert_eq!(
        file.text()
            .unwrap()
            .old_lines
            .iter()
            .map(|line| line.removed)
            .collect::<Vec<_>>(),
        [false, true, false, true, false, true]
    );
    assert!(
        file.text()
            .unwrap()
            .rows
            .iter()
            .any(|row| matches!(row, Row::GhostFragment(1)))
    );
    assert!(
        file.text()
            .unwrap()
            .rows
            .iter()
            .any(|row| matches!(row, Row::Ghost(3)))
    );
    assert!(
        file.text()
            .unwrap()
            .rows
            .iter()
            .any(|row| matches!(row, Row::Ghost(5)))
    );
}

#[test]
fn word_ranges_respect_utf8() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    let file = build_file(
        "file.rs".into(),
        ChangeKind::Modified,
        "let nombre = \"café\";\n".as_bytes().to_vec(),
        "let nombre = \"cafés\";\n".as_bytes().to_vec(),
    )
    .unwrap();
    let line = &file.text().unwrap().lines[0];
    let mut changed = String::new();
    for segment in &line.segments {
        let text = line
            .text
            .get(segment.range.clone())
            .expect("UTF-8 segment boundary");
        if segment.word_highlight {
            changed.push_str(text);
        }
    }
    assert_eq!(changed, "cafés");
    assert_eq!(line.ghost_fragment.as_ref().unwrap().text, "café");
}

#[test]
fn precomputed_width_includes_ghost_fragments() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    let file = build_file(
        "file.txt".into(),
        ChangeKind::Modified,
        b"  return thing.old_method();\n".to_vec(),
        b"  return thing.new_method_with_longer_name();\n".to_vec(),
    )
    .unwrap();
    assert_eq!(file.text().unwrap().old_lines[0].indent_bytes, 2);
    assert_eq!(file.text().unwrap().longest_line_columns, 45);
}

#[test]
fn repeated_equal_lines_keep_old_anchors_in_order() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    let old = "function first() {\n  return 1;\n}\n\n";
    let new = "function first() {\n  return 2;\n}\n\nfunction second() {\n  return 3;\n}\n\n";
    let file = build_file(
        "file.ts".into(),
        ChangeKind::Modified,
        old.as_bytes().to_vec(),
        new.as_bytes().to_vec(),
    )
    .unwrap();
    assert_eq!(file.stats.added, 5);
    assert_eq!(file.stats.removed, 1);
    assert_eq!(
        file.text()
            .unwrap()
            .lines
            .iter()
            .map(|line| line.old_number)
            .collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3), Some(4), None, None, None, None]
    );
    assert_eq!(
        file.text()
            .unwrap()
            .old_lines
            .iter()
            .map(|line| line.removed)
            .collect::<Vec<_>>(),
        [false, true, false, false]
    );
    assert!(
        file.text().unwrap().lines[4..]
            .iter()
            .all(|line| line.kind == LineKind::Added)
    );
    assert!(file.text().unwrap().sections[1].is_new);
}

#[test]
fn dissimilar_pair_stops_pairing_the_remaining_hunk() {
    let diff = diff_lines(
        "if (!token) return res.status(401).end();\nreturn oldValue;\n",
        "if (!token) {\nreturn newValue;\n",
    );
    assert!(diff.lines.iter().all(|line| line.kind == LineKind::Added));
    assert_eq!(diff.lines[0].ghosts[0].number, 1);
    assert_eq!(diff.lines[1].ghosts[0].number, 2);
}

#[test]
fn indented_dissimilar_lines_do_not_pair() {
    let diff = diff_lines(
        "    if (!token) return res.status(401).end();\n",
        "    if (!token) {\n",
    );
    assert_eq!(diff.lines[0].kind, LineKind::Added);
    assert!(diff.lines[0].ghost_fragment.is_none());
    assert_eq!(
        diff.lines[0].ghosts[0].text,
        "    if (!token) return res.status(401).end();"
    );
}

#[test]
fn long_lines_skip_pairing() {
    let old = format!("{}\n", "a".repeat(3000));
    let new = format!("{}b\n", "a".repeat(2999));
    let started = std::time::Instant::now();
    let diff = diff_lines(&old, &new);
    assert_eq!(diff.lines[0].kind, LineKind::Added);
    assert!(diff.lines[0].ghost_fragment.is_none());
    assert_eq!(diff.lines[0].ghosts.len(), 1);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn deleted_empty_file_has_no_range_caption() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    let file = build_file(
        "empty.txt".into(),
        ChangeKind::Deleted,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert!(file.text().unwrap().sections[0].caption.is_empty());
}

#[test]
fn display_columns_count_wide_chars_and_tabs() {
    use astreo::{review::model::build_file, workspace::status::ChangeKind};
    for (source, columns) in [("\tab", 6), ("日本", 4)] {
        let file = build_file(
            "file.txt".into(),
            ChangeKind::Untracked,
            Vec::new(),
            source.as_bytes().to_vec(),
        )
        .unwrap();
        assert_eq!(file.text().unwrap().longest_line_columns, columns);
    }
}

#[test]
fn diff_stats_match_count_changed_lines() {
    let fixtures = [
        (
            "same\nold\nkeep\ndelete\nnext\nlast\n",
            "same\nnew\ninsert\nkeep\nnext\n",
        ),
        (
            "const token = req.headers.authorization?.split(separator)[1];\n",
            "const token = parseBearer(req.headers.authorization);\n",
        ),
        (
            "return res.status(401).end();\n",
            "return res.status(401).json({ error });\n",
        ),
        ("", "added\n"),
        ("removed\n", ""),
        ("same\n", "same\n"),
    ];
    for (old, new) in fixtures {
        let diff = diff_lines(old, new);
        let stats = astreo::review::diff::count_changed_lines(old, new);
        assert_eq!((diff.added, diff.removed), (stats.added, stats.removed));
    }
}

#[test]
fn insert_only_change_has_no_empty_ghost() {
    for (old, new) in [
        ("x = 1;", "x = 1; // c"),
        ("a()", "    a()"),
        ("a( )", "a()"),
    ] {
        let diff = diff_lines(old, new);
        let line = &diff.lines[0];
        assert_eq!(line.kind, LineKind::Modified);
        assert!(line.ghost_fragment.is_none());
        assert!(line.ghosts.is_empty());
        assert!(!line.word_ranges.is_empty());
    }
}
