use astreo::{
    recents::Recents,
    workspace::{
        self, git,
        status::{self, ChangeKind},
    },
};
use std::{fs, path::Path, process::Command};

mod common;
use common::{repository, run_git};

#[test]
fn filter_named_with_equals_cannot_run() {
    let directory = repository();
    fs::write(directory.path().join(".gitattributes"), "* filter=a=b\n").unwrap();
    run_git(directory.path(), &["add", ".gitattributes"]);
    run_git(directory.path(), &["commit", "-qm", "attributes"]);
    let marker = directory.path().join("filter-marker");
    let clean = format!("sh -c 'touch {}; cat'", marker.display());
    run_git(directory.path(), &["config", "filter.a=b.clean", &clean]);
    fs::write(directory.path().join("file.txt"), "changed\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(!marker.exists(), "load ran a configured filter");
    assert_eq!(review.files.len(), 1);
    let summary = workspace::summary(directory.path()).unwrap();
    assert!(!marker.exists(), "summary ran a configured filter");
    assert_eq!(summary.stats, review.stats());
}

#[test]
fn big_binary_is_binary_not_too_long() {
    use astreo::review::model::FileBody;
    let directory = repository();
    let mut contents = vec![b'\n'; 300_000];
    contents[0] = 0;
    fs::write(directory.path().join("binary"), contents).unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 1);
    assert!(matches!(review.files[0].body, FileBody::Binary));
    let summary = workspace::summary(directory.path()).unwrap();
    assert_eq!(summary.unreadable, 0);
    assert_eq!(summary.stats.added, 0);
    assert_eq!(summary.stats.removed, 0);
}

#[test]
fn copy_with_deleted_destination_is_dropped() {
    let changes = status::parse_status(
        b"2 CD N... 100644 100644 000000 abc def C100 copy.txt\0source.txt\0\
          2 RD N... 100644 100644 000000 abc def R100 renamed.txt\0original.txt\0",
    )
    .unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, Path::new("original.txt"));
    assert_eq!(changes[0].kind, ChangeKind::Deleted);
}

#[test]
fn repo_config_cannot_run_programs() {
    use std::os::unix::fs::PermissionsExt;
    let directory = repository();
    let marker = directory.path().join("marker");
    let script = directory.path().join("monitor.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    run_git(
        directory.path(),
        &["config", "core.fsmonitor", script.to_str().unwrap()],
    );
    fs::write(directory.path().join("file.txt"), "new\n").unwrap();
    workspace::load(directory.path()).unwrap();
    assert!(!marker.exists());
}

#[test]
fn repo_filters_cannot_run_programs() {
    let directory = repository();
    fs::write(directory.path().join(".gitattributes"), "* filter=evil\n").unwrap();
    run_git(directory.path(), &["add", ".gitattributes"]);
    run_git(directory.path(), &["commit", "-qm", "attributes"]);
    let marker = directory.path().join("filter-marker");
    let clean = format!("sh -c 'touch {}; cat'", marker.display());
    run_git(directory.path(), &["config", "filter.evil.clean", &clean]);
    fs::write(directory.path().join("file.txt"), "changed\nadded\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(!marker.exists(), "load ran a configured filter");
    let summary = workspace::summary(directory.path()).unwrap();
    assert!(!marker.exists(), "summary ran a configured filter");
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].status, ChangeKind::Modified);
    assert_eq!(review.files[0].text().unwrap().lines[0].text, "changed");
    assert_eq!(review.stats().added, 2);
    assert_eq!(review.stats().removed, 1);
    assert_eq!(summary.stats, review.stats());
}

#[test]
fn staged_rename_then_deleted_shows_deletion() {
    let directory = repository();
    run_git(directory.path(), &["mv", "file.txt", "renamed.txt"]);
    fs::remove_file(directory.path().join("renamed.txt")).unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].path, Path::new("file.txt"));
    assert_eq!(review.files[0].status, ChangeKind::Deleted);
    assert_eq!(review.files[0].text().unwrap().old_lines[0].text, "old");
    assert_eq!(review.stats().removed, 1);
    assert_eq!(review.stats().added, 0);
    let summary = workspace::summary(directory.path()).unwrap();
    assert_eq!(summary.files, 1);
    assert_eq!(summary.stats, review.stats());
    assert_eq!(summary.unreadable, 0);
}

#[test]
fn too_many_lines_become_placeholder() {
    let directory = repository();
    fs::write(directory.path().join("long.txt"), "a\n".repeat(200_001)).unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 1);
    assert!(matches!(
        review.files[0].body,
        astreo::review::model::FileBody::TooLong { lines: 200_001 }
    ));
    assert_eq!(review.stats().added, 0);
    let summary = workspace::summary(directory.path()).unwrap();
    assert_eq!(summary.unreadable, 1);
    assert_eq!(summary.stats, review.stats());
}

#[test]
fn reload_defers_start_loading() {
    let source = include_str!("../src/app_state.rs");
    let reload = source.split("    fn reload(").nth(1).unwrap();
    let reload = reload.split("impl Render").next().unwrap();
    assert!(reload.contains("root_handle(window)"));
    assert!(reload.contains("defer_start_loading(path, comparison, target, cx)"));
    assert!(!reload.contains("\n                start_loading("));
    let deferred = source.split("fn defer_start_loading(").nth(1).unwrap();
    let deferred = deferred.split("\n}").next().unwrap();
    assert!(deferred.contains("cx.defer(move |app| start_loading(path, purpose, target, app))"));
}

#[test]
fn staged_delete_and_untracked_copy_is_one_file() {
    let directory = repository();
    run_git(directory.path(), &["rm", "--cached", "file.txt"]);
    fs::write(directory.path().join("file.txt"), "edited\n").unwrap();
    let output = git::run(
        directory.path(),
        &["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    )
    .unwrap();
    let changes = status::parse_status(&output).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, Path::new("file.txt"));
    assert_eq!(changes[0].kind, ChangeKind::Modified);
}

#[test]
fn corrupt_recents_is_set_aside() {
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    fs::write(&location, "{").unwrap();
    let mut recents = Recents::load_from(location.clone()).unwrap();
    assert!(recents.entries.is_empty());
    assert!(
        recents
            .notice
            .as_ref()
            .unwrap()
            .contains("Recientes dañados")
    );
    assert_eq!(fs::read(location.with_extension("json.bad")).unwrap(), b"{");
    recents.record(directory.path()).unwrap();
    assert_eq!(Recents::load_from(location).unwrap().entries.len(), 1);
}

#[test]
fn broken_head_is_an_error_not_all_added() {
    let directory = repository();
    let branch = git::run(directory.path(), &["branch", "--show-current"]).unwrap();
    let branch = String::from_utf8(branch).unwrap();
    fs::write(
        directory.path().join(".git/refs/heads").join(branch.trim()),
        "garbage\n",
    )
    .unwrap();
    assert!(matches!(
        workspace::load(directory.path()),
        Err(workspace::OpenError::Failed(_))
    ));
}

#[test]
fn special_and_vanished_files_do_not_abort() {
    use astreo::review::model::FileBody;
    let directory = repository();
    let tracked_path = directory.path().join("file.txt");
    fs::remove_file(&tracked_path).unwrap();
    let status = Command::new("mkfifo").arg(&tracked_path).status().unwrap();
    assert!(status.success());
    let huge_path = directory.path().join("huge.txt");
    fs::File::create(&huge_path)
        .unwrap()
        .set_len(workspace::MAX_FILE_BYTES + 1)
        .unwrap();
    fs::write(directory.path().join("healthy.txt"), "healthy\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(
        review.files.iter().any(
            |file| file.path == Path::new("file.txt") && matches!(file.body, FileBody::Special)
        )
    );
    assert!(
        review
            .files
            .iter()
            .any(|file| file.path == Path::new("huge.txt")
                && matches!(file.body, FileBody::TooLarge { .. }))
    );
    assert!(review.files.iter().any(
        |file| file.path == Path::new("healthy.txt") && matches!(file.body, FileBody::Text(_))
    ));
    assert!(matches!(
        workspace::read_working_file(&directory.path().join("vanished"), &ChangeKind::Modified),
        Err(workspace::FileReadError::Unreadable { .. })
    ));
}

#[test]
fn files_follow_sidebar_order() {
    let directory = repository();
    fs::create_dir(directory.path().join(".claude")).unwrap();
    fs::create_dir(directory.path().join("src")).unwrap();
    for filename in ["Cargo.lock", ".claude/a.md", "src/x.rs", "README.md"] {
        fs::write(directory.path().join(filename), "new\n").unwrap();
    }
    let review = workspace::load(directory.path()).unwrap();
    let paths: Vec<_> = review
        .files
        .iter()
        .map(|file| file.path.to_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [".claude/a.md", "src/x.rs", "Cargo.lock", "README.md"]
    );
}

#[test]
fn summary_matches_full_load() {
    let directory = repository();
    let unchanged = "keep one\nkeep two\nkeep three\nkeep four\nkeep five\n";
    fs::write(
        directory.path().join("before.txt"),
        format!("original\n{unchanged}"),
    )
    .unwrap();
    fs::write(directory.path().join("deleted.txt"), "removed\n").unwrap();
    run_git(directory.path(), &["add", "."]);
    run_git(directory.path(), &["commit", "-qm", "more tracked files"]);
    fs::rename(
        directory.path().join("before.txt"),
        directory.path().join("after.txt"),
    )
    .unwrap();
    fs::write(
        directory.path().join("after.txt"),
        format!("changed\n{unchanged}"),
    )
    .unwrap();
    fs::remove_file(directory.path().join("deleted.txt")).unwrap();
    fs::write(directory.path().join("staged.txt"), "staged\n").unwrap();
    run_git(directory.path(), &["add", "."]);
    fs::write(directory.path().join("file.txt"), "changed\nadded\n").unwrap();
    fs::write(directory.path().join("new.txt"), "new\rtext\n").unwrap();
    fs::write(directory.path().join("binary"), b"\0binary").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    let summary = workspace::summary(directory.path()).unwrap();
    assert_eq!(summary.worktree, review.worktree);
    assert_eq!(summary.repository, review.repository);
    assert_eq!(summary.branch, review.branch);
    assert_eq!(summary.files, review.files.len());
    assert_eq!(summary.stats, review.stats());
    assert_eq!(summary.files, 6);
    assert_eq!(summary.stats.added, 6);
    assert_eq!(summary.stats.removed, 3);
}

#[test]
fn new_paths_with_newlines_have_empty_head_content() {
    use astreo::review::model::FileBody;
    let directory = repository();
    fs::write(directory.path().join("line\nbreak.txt"), "new\n").unwrap();
    fs::write(directory.path().join("healthy.txt"), "normal\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(
        review
            .files
            .iter()
            .any(|file| file.path == Path::new("line\nbreak.txt")
                && matches!(file.body, FileBody::Text(_)))
    );
    assert!(review.files.iter().any(
        |file| file.path == Path::new("healthy.txt") && matches!(file.body, FileBody::Text(_))
    ));
}

#[test]
fn recents_failure_preserves_original_and_removes_temporary_files() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    let mut recents = Recents::load_from(location.clone()).unwrap();
    recents.record(Path::new("/original")).unwrap();
    let original = fs::read(&location).unwrap();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = recents.record(Path::new("/failure"));
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let error = result.unwrap_err();
    assert!(
        error
            .to_string()
            .contains(directory.path().to_str().unwrap())
    );
    assert_eq!(fs::read(&location).unwrap(), original);
    assert_eq!(recents.entries[0].path, Path::new("/original"));
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn recents_rename_failure_keeps_original_and_cleans_temporary_file() {
    let directory = tempfile::tempdir().unwrap();
    let location = directory.path().join("recents.json");
    let mut recents = Recents::load_from(location.clone()).unwrap();
    recents.record(Path::new("/original")).unwrap();
    let original = fs::read(&location).unwrap();
    assert!(
        Command::new("chflags")
            .arg("uchg")
            .arg(&location)
            .status()
            .unwrap()
            .success()
    );
    let result = recents.record(Path::new("/failure"));
    let unlocked = Command::new("chflags")
        .arg("nouchg")
        .arg(&location)
        .status()
        .unwrap();
    assert!(unlocked.success());
    assert!(result.is_err());
    assert_eq!(fs::read(&location).unwrap(), original);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn oversized_head_blob_is_not_read_into_review() {
    use astreo::review::model::FileBody;
    let directory = repository();
    let path = directory.path().join("huge.txt");
    fs::File::create(&path)
        .unwrap()
        .set_len(workspace::MAX_FILE_BYTES + 1)
        .unwrap();
    run_git(directory.path(), &["add", "huge.txt"]);
    run_git(directory.path(), &["commit", "-qm", "large blob"]);
    fs::write(&path, "tiny\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.files.len(), 1);
    assert!(
        matches!(review.files[0].body, FileBody::TooLarge { bytes } if bytes == workspace::MAX_FILE_BYTES + 1)
    );
    assert_eq!(review.stats().added, 0);
    assert_eq!(review.stats().removed, 0);
    assert_eq!(
        workspace::summary(directory.path()).unwrap().stats,
        review.stats()
    );
}

#[test]
fn unavailable_head_blob_is_unreadable_instead_of_all_added() {
    use astreo::review::model::FileBody;
    let directory = repository();
    let object = git::run(
        directory.path(),
        &["rev-parse", "--verify", "HEAD:file.txt"],
    )
    .unwrap();
    let object = String::from_utf8(object).unwrap();
    let object = object.trim();
    fs::remove_file(
        directory
            .path()
            .join(".git/objects")
            .join(&object[..2])
            .join(&object[2..]),
    )
    .unwrap();
    fs::write(directory.path().join("file.txt"), "changed\n").unwrap();
    fs::write(directory.path().join("healthy.txt"), "new\n").unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(
        review
            .files
            .iter()
            .any(|file| file.path == Path::new("file.txt")
                && matches!(file.body, FileBody::Unreadable { .. }))
    );
    assert!(review.files.iter().any(
        |file| file.path == Path::new("healthy.txt") && matches!(file.body, FileBody::Text(_))
    ));
}

#[test]
fn missing_folder_is_not_git_missing() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("moved-project");
    let error = workspace::load(&missing).unwrap_err();
    assert!(matches!(error, workspace::OpenError::Missing(ref path) if path == &missing));
    assert_eq!(error.to_string(), "moved-project ya no existe");
}

#[test]
fn summary_counts_unreadable_files() {
    let directory = repository();
    fs::write(directory.path().join("file.txt"), "new\nadded\n").unwrap();
    fs::File::create(directory.path().join("large.txt"))
        .unwrap()
        .set_len(workspace::MAX_FILE_BYTES + 1)
        .unwrap();
    let summary = workspace::summary(directory.path()).unwrap();
    assert_eq!(summary.unreadable, 1);
    assert_eq!(summary.stats.added, 2);
    assert_eq!(summary.stats.removed, 1);
}

#[test]
fn too_long_label_formats_counts() {
    use astreo::utils::too_long_label;
    assert_eq!(
        too_long_label(250_000),
        "Archivo demasiado largo · 250.000 líneas"
    );
    assert_eq!(
        too_long_label(1_200_000),
        "Archivo demasiado largo · 1,2 M líneas"
    );
    assert_eq!(
        too_long_label(1_000_000),
        "Archivo demasiado largo · 1,0 M líneas"
    );
    assert_eq!(
        too_long_label(999_999),
        "Archivo demasiado largo · 999.999 líneas"
    );
}

#[test]
fn old_or_new_line_limit_uses_larger_version() {
    use astreo::review::model::{FileBody, build_file};
    for (old_lines, new_lines, expected) in [(200_001, 1, 200_001), (200_001, 250_000, 250_000)] {
        let file = build_file(
            "long.txt".into(),
            ChangeKind::Modified,
            "a\r\n".repeat(old_lines).into_bytes(),
            "b\r".repeat(new_lines).into_bytes(),
        )
        .unwrap();
        assert!(matches!(file.body, FileBody::TooLong { lines } if lines == expected));
    }
}
