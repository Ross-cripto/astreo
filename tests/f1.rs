use astreo::{
    recents::Recents,
    review::{
        diff::{LineKind, diff_lines},
        model::{FileBody, Row},
        sections::sections_for,
        syntax::language_for_path,
    },
    workspace::{
        self, OpenError, git,
        status::{ChangeKind, parse_status},
    },
};
use std::{fs, path::Path, process::Command};

fn fixture_git(directory: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Astreo Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Astreo Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn git_rejects_non_allowlisted_subcommands() {
    let directory = tempfile::tempdir().unwrap();
    for command in ["commit", "checkout", "add", "reset", "-c", "log"] {
        assert!(
            git::run(directory.path(), &[command])
                .unwrap_err()
                .to_string()
                .contains("permitido")
        );
    }
    for arguments in [
        vec!["config", "core.x", "y"],
        vec!["config", "--get-regexp", "."],
    ] {
        assert!(
            git::run(directory.path(), &arguments)
                .unwrap_err()
                .to_string()
                .contains("no permitida")
        );
    }
}

#[test]
fn status_parses_porcelain_v2_records() {
    let fixture = b"1 .M N... 100644 100644 100644 abc def file with spaces.rs\0\
1 A. N... 000000 100644 100644 abc def added.rs\0\
1 .D N... 100644 100644 000000 abc def deleted.rs\0\
2 R. N... 100644 100644 100644 abc def R100 new name.rs\0old name.rs\0\
? untracked file.rs\0! ignored\0\
1 AM N... 000000 100644 100644 abc def staged-and-edited.rs\0";
    let changes = parse_status(fixture).unwrap();
    assert_eq!(changes.len(), 6);
    assert_eq!(changes[0].path, Path::new("file with spaces.rs"));
    assert_eq!(changes[0].kind, ChangeKind::Modified);
    assert_eq!(changes[1].kind, ChangeKind::Added);
    assert_eq!(changes[2].kind, ChangeKind::Deleted);
    assert_eq!(
        changes[3].kind,
        ChangeKind::Renamed {
            from: "old name.rs".into()
        }
    );
    assert_eq!(changes[1].path, Path::new("added.rs"));
    assert_eq!(changes[2].path, Path::new("deleted.rs"));
    assert_eq!(changes[3].path, Path::new("new name.rs"));
    assert_eq!(changes[4].path, Path::new("untracked file.rs"));
    assert_eq!(changes[5].path, Path::new("staged-and-edited.rs"));
    assert_eq!(changes[5].kind, ChangeKind::Added);
    assert_eq!(changes[4].kind, ChangeKind::Untracked);
}

#[test]
fn opens_temp_repo_with_all_change_kinds() {
    let directory = tempfile::tempdir().unwrap();
    fixture_git(directory.path(), &["init", "-q"]);
    for name in ["modified.rs", "deleted.rs", "before.rs"] {
        fs::write(directory.path().join(name), "fn before() {}\n").unwrap();
    }
    fixture_git(directory.path(), &["add", "."]);
    fixture_git(directory.path(), &["commit", "-qm", "initial"]);
    fs::write(directory.path().join("modified.rs"), "fn after() {}\n").unwrap();
    fs::remove_file(directory.path().join("deleted.rs")).unwrap();
    fixture_git(directory.path(), &["mv", "before.rs", "after.rs"]);
    fs::write(directory.path().join("untracked.rs"), "fn new() {}\n").unwrap();
    fs::write(directory.path().join("binary"), b"a\0b").unwrap();
    fs::write(directory.path().join("after.rs"), "fn after() {}\n").unwrap();
    fs::write(directory.path().join("a b.rs"), "fn spaced() {}\n").unwrap();
    fs::write(directory.path().join("café.rs"), "fn café() {}\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 7);
    for (path, kind) in [
        ("modified.rs", ChangeKind::Modified),
        ("deleted.rs", ChangeKind::Deleted),
        (
            "after.rs",
            ChangeKind::Renamed {
                from: "before.rs".into(),
            },
        ),
        ("untracked.rs", ChangeKind::Untracked),
        ("a b.rs", ChangeKind::Untracked),
        ("café.rs", ChangeKind::Untracked),
    ] {
        let file = review
            .files
            .iter()
            .find(|file| file.path == Path::new(path))
            .unwrap();
        assert_eq!(file.status, kind, "{path}");
    }
    assert!(
        review
            .files
            .iter()
            .any(|file| matches!(file.body, FileBody::Binary))
    );
    assert_eq!(review.stats().added, 5);
    assert_eq!(review.stats().removed, 3);
    assert!(
        review
            .files
            .iter()
            .find(|file| file.path == Path::new("after.rs"))
            .unwrap()
            .text()
            .unwrap()
            .old_lines[0]
            .text
            == "fn before() {}"
    );
}

#[test]
fn repo_without_commits_lists_everything_added() {
    let directory = tempfile::tempdir().unwrap();
    fixture_git(directory.path(), &["init", "-q"]);
    fs::write(directory.path().join("new.rs"), "fn first() {}\n").unwrap();
    fixture_git(directory.path(), &["add", "."]);
    fs::write(directory.path().join("other.txt"), "hello\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 2);
    assert!(
        review
            .files
            .iter()
            .all(|file| file.status == ChangeKind::Added)
    );
    assert_eq!(review.stats().added, 2);
}

#[test]
fn not_a_repo_returns_not_git() {
    assert!(matches!(
        workspace::load(tempfile::tempdir().unwrap().path()),
        Err(OpenError::NotGit(_))
    ));
}

#[test]
fn ghost_lines_attach_above_their_change() {
    let diff = diff_lines(
        "same\nold\nkeep\ndelete\nnext\nlast\n",
        "same\nnew\ninsert\nkeep\nnext\n",
    );
    assert_eq!(diff.lines[1].ghosts[0].text, "old");
    assert_eq!(diff.lines[1].kind, LineKind::Added);
    assert_eq!(diff.lines[2].kind, LineKind::Added);
    assert_eq!(diff.lines[4].ghosts[0].text, "delete");
    assert_eq!(diff.trailing_ghosts[0].text, "last");
}

#[test]
fn modified_lines_carry_word_ranges() {
    let diff = diff_lines(
        "return res.status(401).end();\n",
        "return res.status(401).json({ error });\n",
    );
    let line = &diff.lines[0];
    let changed: String = line
        .word_ranges
        .iter()
        .map(|range| &line.text[range.clone()])
        .collect();
    assert_eq!(changed, "json({ error })");
}

#[test]
fn sections_use_innermost_definition() {
    let fixtures = [
        (
            "ts",
            "class A {\n method() {\n return 1;\n }\n}\n",
            "method()",
        ),
        (
            "tsx",
            "class A {\n method() {\n return <p/>;\n }\n}\n",
            "method()",
        ),
        (
            "js",
            "class A {\n method() {\n return 1;\n }\n}\n",
            "method()",
        ),
        (
            "py",
            "class A:\n def method(self):\n  return 1\n",
            "method()",
        ),
        (
            "rs",
            "struct A;\nimpl A {\n fn method() { let value = 1; }\n}\n",
            "method()",
        ),
        (
            "go",
            "package main\ntype A struct {}\nfunc (a A) method() int { return 1 }\n",
            "method()",
        ),
        (
            "swift",
            "class A {\n func method() -> Int {\n return 1\n }\n}\n",
            "method()",
        ),
        (
            "java",
            "class A {\n int method() {\n return 1;\n }\n}\n",
            "method()",
        ),
        (
            "kt",
            "class A {\n fun method(): Int {\n return 1\n }\n}\n",
            "method()",
        ),
        (
            "rb",
            "class A\n def method\n  return 1\n end\nend\n",
            "method()",
        ),
        (
            "c",
            "typedef struct { int value; } A;\nint method() {\n return 1;\n}\n",
            "method()",
        ),
        (
            "cpp",
            "class A {\n int method() {\n return 1;\n }\n};\n",
            "method()",
        ),
        (
            "cs",
            "class A {\n int method() {\n return 1;\n }\n}\n",
            "method()",
        ),
    ];
    for (extension, source, expected) in fixtures {
        let old = source
            .replace("return 1", "return 0")
            .replace("value = 1", "value = 0")
            .replace("<p/>", "<b/>");
        let diff = diff_lines(&old, source);
        let path = format!("fixture.{extension}");
        let sections = sections_for(Path::new(&path), source, &diff).unwrap();
        assert_eq!(sections[0].title, expected, "{extension}");
        assert!(language_for_path(Path::new(&path)).is_some());
    }
}

#[test]
fn sections_fall_back_to_hunks() {
    let source = "first: 1\nsecond: 3\n";
    let sections = sections_for(
        Path::new("file.yaml"),
        source,
        &diff_lines("first: 1\nsecond: 2\n", source),
    )
    .unwrap();
    assert_eq!(sections[0].title, "Líneas 1–2");
}

#[test]
fn new_symbol_caption_says_nueva() {
    let source = "fn added() {\n    println!(\"new\");\n}\n";
    let sections = sections_for(Path::new("new.rs"), source, &diff_lines("", source)).unwrap();
    assert_eq!(sections[0].caption, "Nueva · líneas 1–3");
}

#[test]
fn folds_count_unchanged_lines() {
    let source = format!("fn first() {{ 2 }}\n{}fn last() {{ 2 }}\n", "\n".repeat(14));
    let old = source.replace("2", "1");
    let file = astreo::review::model::build_file(
        "file.rs".into(),
        ChangeKind::Modified,
        old.into_bytes(),
        source.into_bytes(),
    )
    .unwrap();
    assert!(
        file.text()
            .unwrap()
            .rows
            .iter()
            .any(|row| matches!(row, Row::Fold { range } if range.len() == 14))
    );
    assert_eq!(
        astreo::utils::unchanged_lines_label(14),
        "14 líneas sin cambios"
    );
    assert_eq!(
        astreo::utils::unchanged_lines_label(1),
        "1 línea sin cambios"
    );
}

#[test]
fn recents_keep_last_twelve_and_write_atomically() {
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    let mut recents = Recents::load_from(location.clone()).unwrap();
    for index in 0..13 {
        recents
            .record(Path::new(&format!("/repo/{index}")))
            .unwrap();
    }
    assert_eq!(recents.entries.len(), 12);
    assert_eq!(recents.entries[0].path, Path::new("/repo/12"));
    let original = fs::read(&location).unwrap();
    let restored = Recents::load_from(location.clone()).unwrap();
    assert_eq!(restored.entries.len(), 12);
    assert_eq!(fs::read(&location).unwrap(), original);
    let lock = Command::new("chflags")
        .args(["uchg"])
        .arg(&location)
        .status()
        .unwrap();
    assert!(lock.success());
    let failed_record = recents.record(Path::new("/repo/failed"));
    let unlock = Command::new("chflags")
        .args(["nouchg"])
        .arg(&location)
        .status()
        .unwrap();
    assert!(unlock.success());
    assert!(failed_record.is_err());
    assert_eq!(fs::read(&location).unwrap(), original);
    assert_eq!(recents.entries[0].path, Path::new("/repo/12"));
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn greeting_follows_local_hour() {
    for (hour, expected) in [
        (5, "Buenas noches"),
        (6, "Buenos días"),
        (12, "Buenas tardes"),
        (19, "Buenas tardes"),
        (20, "Buenas noches"),
    ] {
        assert_eq!(astreo::ui::inicio::greeting(hour), expected);
    }
}

#[test]
fn all_language_queries_compile_and_highlight_both_versions() {
    use astreo::review::syntax::{SyntaxToken, highlight};
    let fixtures = [
        ("ts", "function value(): number { return 42; }"),
        ("tsx", "function View() { return <p>hello</p>; }"),
        ("js", "function value() { return 42; }"),
        ("jsx", "function View() { return <p>hello</p>; }"),
        ("py", "def value():\n return 42\n"),
        ("rs", "fn value() -> i32 { 42 }"),
        ("go", "package main\nfunc value() int { return 42 }"),
        ("swift", "func value() -> Int { return 42 }"),
        ("java", "class A { int value() { return 42; } }"),
        ("kt", "fun value(): Int { return 42 }"),
        ("rb", "def value\n 42\nend\n"),
        ("c", "int value() { return 42; }"),
        ("cpp", "int value() { return 42; }"),
        ("cs", "class A { int Value() { return 42; } }"),
    ];
    for (extension, source) in fixtures {
        let path = format!("fixture.{extension}");
        let spans = highlight(Path::new(&path), source).unwrap();
        assert!(
            spans.iter().any(|span| span.token != SyntaxToken::Code),
            "{extension} has no highlights"
        );
        let file = astreo::review::model::build_file(
            path.into(),
            ChangeKind::Modified,
            source.replace("42", "41").into_bytes(),
            source.as_bytes().to_vec(),
        )
        .unwrap();
        assert!(
            file.text().unwrap().old_lines.iter().any(|line| line
                .segments
                .iter()
                .any(|segment| segment.token != SyntaxToken::Code)),
            "old {extension}"
        );
        assert!(
            file.text().unwrap().lines.iter().any(|line| line
                .segments
                .iter()
                .any(|segment| segment.token != SyntaxToken::Code)),
            "new {extension}"
        );
    }
}

#[test]
fn opening_file_urls_decodes_spaces_unicode_and_reserved_characters() {
    use astreo::app_state::path_from_file_url;
    assert_eq!(
        path_from_file_url("file:///tmp/caf%C3%A9%20%23repo").unwrap(),
        Path::new("/tmp/café #repo")
    );
    assert_eq!(
        path_from_file_url("file://localhost/tmp/repo").unwrap(),
        Path::new("/tmp/repo")
    );
    for url in [
        "https://example.invalid",
        "file://remote/repo",
        "file:///tmp/%zz",
        "file:///tmp/%00",
    ] {
        assert!(path_from_file_url(url).is_err());
    }
}

#[test]
fn staged_and_unstaged_changes_read_final_disk_contents() {
    let directory = tempfile::tempdir().unwrap();
    fixture_git(directory.path(), &["init", "-q"]);
    fs::write(directory.path().join("file.rs"), "fn original() {}\n").unwrap();
    fixture_git(directory.path(), &["add", "."]);
    fixture_git(directory.path(), &["commit", "-qm", "initial"]);
    fs::write(directory.path().join("file.rs"), "fn staged() {}\n").unwrap();
    fixture_git(directory.path(), &["add", "."]);
    fs::write(directory.path().join("file.rs"), "fn final_version() {}\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(
        review.files[0].text().unwrap().lines[0].text,
        "fn final_version() {}"
    );
    assert_eq!(
        review.files[0].text().unwrap().old_lines[0].text,
        "fn original() {}"
    );
}

#[test]
fn linked_worktrees_share_repository_and_have_distinct_roots() {
    let directory = tempfile::tempdir().unwrap();
    let primary = directory.path().join("primary");
    let linked = directory.path().join("linked");
    fs::create_dir(&primary).unwrap();
    fixture_git(&primary, &["init", "-q"]);
    fs::write(primary.join("file.rs"), "fn initial() {}\n").unwrap();
    fixture_git(&primary, &["add", "."]);
    fixture_git(&primary, &["commit", "-qm", "initial"]);
    fixture_git(
        &primary,
        &["worktree", "add", "-qb", "linked", linked.to_str().unwrap()],
    );
    let first = workspace::load(&primary).unwrap();
    let second = workspace::load(&linked).unwrap();
    assert_ne!(first.worktree, second.worktree);
    assert_eq!(first.repository, second.repository);
    assert_eq!(second.branch, "linked");
    assert_eq!(workspace::worktrees::list(&primary).unwrap().len(), 2);
}

#[test]
fn keyboard_navigation_walks_sections_across_files() {
    use astreo::review::model::{ReviewSet, build_file};
    let source = format!(
        "fn first() {{ 2 }}\n{}fn second() {{ 2 }}\n",
        "\n".repeat(14)
    );
    let first = build_file(
        "first.rs".into(),
        ChangeKind::Modified,
        source.replace('2', "1").into_bytes(),
        source.into_bytes(),
    )
    .unwrap();
    let second = build_file(
        "second.rs".into(),
        ChangeKind::Untracked,
        Vec::new(),
        b"fn last() {}\n".to_vec(),
    )
    .unwrap();
    let review = ReviewSet {
        worktree: "/repo".into(),
        repository: "/repo/.git".into(),
        branch: "main".into(),
        head_commit: None,
        comparison: Default::default(),
        files: vec![
            first,
            build_file(
                "binary".into(),
                ChangeKind::Untracked,
                Vec::new(),
                b"a\0b".to_vec(),
            )
            .unwrap(),
            build_file(
                "deleted".into(),
                ChangeKind::Deleted,
                b"old\n".to_vec(),
                Vec::new(),
            )
            .unwrap(),
            second,
        ],
        last_change: None,
        notice: None,
    };
    assert_eq!(review.section_destination(0, 0, true), Some((0, 1)));
    assert_eq!(review.section_destination(0, 1, true), Some((1, 0)));
    assert_eq!(review.section_destination(1, 0, false), Some((0, 1)));
    assert_eq!(review.section_destination(0, 0, false), None);
    assert_eq!(review.section_destination(1, 0, true), Some((2, 0)));
    assert_eq!(review.section_destination(2, 0, true), Some((3, 0)));
    assert_eq!(review.section_destination(3, 0, false), Some((2, 0)));
    assert_eq!(review.section_destination(3, 0, true), None);
}

#[test]
fn file_urls_accept_uppercase_scheme_and_strip_query_and_fragment() {
    use astreo::app_state::path_from_file_url;
    assert_eq!(
        path_from_file_url("FILE:///tmp/repo?open=1#file").unwrap(),
        Path::new("/tmp/repo")
    );
    assert_eq!(
        path_from_file_url("FiLe://localhost/tmp/a%3Fb%23c?q=1").unwrap(),
        Path::new("/tmp/a?b#c")
    );
}

#[test]
fn oversized_file_label_uses_rounded_megabytes_and_decimal_comma() {
    use astreo::ui::code_panel::file_size_label;
    assert_eq!(file_size_label(100 * 1024 * 1024 + 1), "100 MB");
    assert_eq!(file_size_label(2_254_857_830), "2,1 GB");
}
