mod common;

use astreo::workspace::{
    self, OpenError,
    compare::{self, CompareTarget},
    git,
    status::ChangeKind,
};
use common::{commit_file, repository, run_git};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};

fn head(path: &Path) -> String {
    String::from_utf8(git::run(path, &["rev-parse", "HEAD"]).unwrap())
        .unwrap()
        .trim()
        .into()
}

#[test]
fn git_compare_arguments_are_validated() {
    let directory = repository();
    let oid = head(directory.path());
    for invalid in [
        "HEAD",
        "main",
        "-o",
        "--output=/tmp/x",
        "abcdef0",
        "abc..HEAD",
        "refs/heads/../x",
    ] {
        for arguments in [
            vec!["merge-base", invalid, &oid],
            vec!["rev-list", "--count", invalid],
            vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-renames",
                "--name-only",
                "-z",
                invalid,
                &oid,
                "--",
            ],
            vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-renames",
                "--name-only",
                "-z",
                &oid,
                invalid,
                "--",
            ],
            vec![
                "for-each-ref",
                git::REF_FORMAT,
                invalid,
                "refs/remotes/origin",
            ],
            vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--name-status",
                "-z",
                "-M",
                invalid,
                "--",
            ],
            vec![
                "log",
                "--no-color",
                "-z",
                "--format=%H%x1f%h%x1f%ct%x1f%s",
                "--max-count=1",
                invalid,
            ],
        ] {
            assert!(
                git::run(directory.path(), &arguments)
                    .unwrap_err()
                    .to_string()
                    .contains("permitido")
            );
        }
    }
    assert!(
        git::run(
            directory.path(),
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--name-only",
                "-z",
                &oid,
                &oid,
                "--",
            ],
        )
        .unwrap_err()
        .to_string()
        .contains("permitido")
    );
    assert!(!git::valid_refname("refs/heads/../x"));
    assert!(!git::valid_refname("refs/heads/x.lock"));
    assert!(git::valid_refname("refs/remotes/origin/feature"));
    assert!(git::is_object_id(&oid));
    assert!(git::is_object_id(&"a".repeat(64)));
    for invalid in [
        "refs/heads/",
        "refs/heads/a b",
        "refs/heads/a\\b",
        "refs/heads/a\nb",
        "refs/tags/x",
        "refs/heads/x~3",
        "refs/heads/x@{1}",
        "refs/heads/x^{tree}",
        "refs/heads/x/",
        "refs/heads/x.",
        "refs/heads/x//y",
        "refs/heads/x?",
        "refs/heads/x*",
        "refs/heads/x[",
        "refs/heads/x:y",
    ] {
        assert!(!git::valid_refname(invalid));
        assert!(
            git::verify_commit(directory.path(), invalid)
                .unwrap_err()
                .to_string()
                .contains("permitido")
        );
    }
    for invalid in ["abc", "ABCD", "abcg"] {
        assert!(!git::valid_hash_query(invalid));
    }
    assert!(!git::valid_hash_query(&"a".repeat(65)));
    assert!(!git::valid_hash_query("HEAD"));
    assert!(git::valid_hash_query("abcd"));
}

#[test]
fn branch_comparison_shows_commits_and_uncommitted() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(directory.path(), "committed.txt", b"committed\n", "feature");
    commit_file(directory.path(), "second.txt", b"second\n", "second commit");
    fs::write(directory.path().join("file.txt"), b"edited\n").unwrap();
    fs::write(directory.path().join("untracked.txt"), b"pending\n").unwrap();
    let target = CompareTarget::Branch {
        refname: "refs/heads/main".into(),
    };
    let review = workspace::load_target(directory.path(), &target).unwrap();
    assert_eq!(review.files.len(), 4);
    assert_eq!(review.comparison.commits, Some(2));
    assert_eq!(review.stats().added, 4);
    assert_eq!(review.stats().removed, 1);
    assert_eq!(review.comparison.target, target);
    assert_eq!(
        workspace::summary_for(directory.path(), &target).unwrap().0,
        4
    );
}

#[test]
fn branch_comparison_uses_merge_base() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    let base = head(directory.path());
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(directory.path(), "feature.txt", b"feature\n", "feature");
    run_git(directory.path(), &["checkout", "-q", "main"]);
    commit_file(directory.path(), "main-only.txt", b"main\n", "main");
    run_git(directory.path(), &["checkout", "-q", "feature"]);
    let review = workspace::load_target(
        directory.path(),
        &CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        },
    )
    .unwrap();
    assert_eq!(review.comparison.base, Some(base));
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].path, Path::new("feature.txt"));
}

#[test]
fn commit_comparison_uses_commit_as_base() {
    let directory = repository();
    let base = head(directory.path());
    commit_file(directory.path(), "file.txt", b"new\n", "change");
    let target = CompareTarget::Commit { oid: base.clone() };
    let review = workspace::load_target(directory.path(), &target).unwrap();
    assert_eq!(review.comparison.base, Some(base));
    assert_eq!(review.files[0].stats.added, 1);
    assert_eq!(review.files[0].stats.removed, 1);
    assert_eq!(
        workspace::reload(directory.path(), &review)
            .unwrap()
            .comparison
            .target,
        target
    );
}

#[test]
fn renamed_file_in_branch_comparison_keeps_rename() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    run_git(directory.path(), &["mv", "file.txt", "renamed.txt"]);
    run_git(directory.path(), &["commit", "-qm", "rename"]);
    let review = workspace::load_target(
        directory.path(),
        &CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        },
    )
    .unwrap();
    assert_eq!(
        review.files[0].status,
        ChangeKind::Renamed {
            from: "file.txt".into()
        }
    );
}

#[test]
fn worktree_comparison_diffs_both_working_trees() {
    let directory = repository();
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::write(sibling.join("file.txt"), b"other\n").unwrap();
    fs::write(directory.path().join("new.txt"), b"new\n").unwrap();
    let target = CompareTarget::Worktree {
        path: sibling.clone(),
    };
    let review = workspace::load_target(directory.path(), &target).unwrap();
    assert_eq!(review.files.len(), 2);
    assert_eq!(review.files[0].stats.removed, 1);
    let base_identity = review.files[0].base_identity;
    fs::write(sibling.join("file.txt"), b"changed again\n").unwrap();
    let reloaded = workspace::reload(directory.path(), &review).unwrap();
    assert_ne!(reloaded.files[0].base_identity, base_identity);
    assert_eq!(
        compare::siblings(directory.path()).unwrap().siblings[0]
            .changed
            .len(),
        1
    );
}

#[test]
fn worktree_comparison_shows_both_sides_of_a_committed_rename() {
    let directory = repository();
    run_git(directory.path(), &["mv", "file.txt", "old.txt"]);
    run_git(directory.path(), &["commit", "-qm", "old path"]);
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    run_git(&sibling, &["mv", "old.txt", "new.txt"]);
    run_git(&sibling, &["commit", "-qm", "rename"]);

    let review = workspace::load_target(
        &sibling,
        &CompareTarget::Worktree {
            path: directory.path().into(),
        },
    )
    .unwrap();

    assert_eq!(review.files.len(), 2);
    assert_eq!(review.files[0].path, Path::new("new.txt"));
    assert_eq!(review.files[0].status, ChangeKind::Added);
    assert_eq!(review.files[1].path, Path::new("old.txt"));
    assert_eq!(review.files[1].status, ChangeKind::Deleted);
}

#[test]
fn comparison_load_rejects_another_worktree() {
    let outer = repository();
    fs::write(outer.path().join(".git/info/exclude"), "inner/\n").unwrap();
    let inner = outer.path().join("inner");
    fs::create_dir(&inner).unwrap();
    run_git(&inner, &["init", "-q"]);
    run_git(&inner, &["config", "user.email", "test@example.com"]);
    run_git(&inner, &["config", "user.name", "Test"]);
    commit_file(&inner, "inner.txt", b"inner\n", "inner");
    let review = workspace::load_target_in(&inner, &CompareTarget::Uncommitted).unwrap();
    assert_eq!(review.worktree, inner.canonicalize().unwrap());

    fs::remove_dir_all(inner.join(".git")).unwrap();
    assert!(matches!(
        workspace::load_target_in(&inner, &CompareTarget::Uncommitted),
        Err(OpenError::WorktreeChanged)
    ));
}

#[test]
fn submodule_working_tree_is_not_inspected() {
    let directory = repository();
    let source = repository();
    run_git(
        directory.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            source.path().to_str().unwrap(),
            "sub",
        ],
    );
    let submodule = directory.path().join("sub");
    run_git(&submodule, &["config", "user.email", "test@example.com"]);
    run_git(&submodule, &["config", "user.name", "Test"]);
    commit_file(
        &submodule,
        ".gitattributes",
        b"* filter=mark\n",
        "attributes",
    );
    run_git(
        directory.path(),
        &[
            "config",
            "-f",
            ".gitmodules",
            "submodule.sub.ignore",
            "none",
        ],
    );
    run_git(directory.path(), &["add", ".gitmodules", "sub"]);
    run_git(directory.path(), &["commit", "-qm", "submodule"]);
    let markers = tempfile::tempdir().unwrap();
    let marker = markers.path().join("filter-marker");
    let clean = format!("touch '{}'; cat", marker.display());
    run_git(&submodule, &["config", "filter.mark.clean", &clean]);
    fs::write(submodule.join("file.txt"), b"edited inside submodule\n").unwrap();

    let review = workspace::load(directory.path()).unwrap();
    assert!(!marker.exists(), "load ran a submodule filter");
    workspace::summary(directory.path()).unwrap();
    assert!(!marker.exists(), "summary ran a submodule filter");
    assert!(
        !review
            .files
            .iter()
            .any(|file| file.path == Path::new("sub"))
    );

    run_git(&submodule, &["add", "file.txt"]);
    run_git(&submodule, &["commit", "-qm", "submodule commit"]);
    fs::remove_file(&marker).unwrap();
    let review = workspace::load(directory.path()).unwrap();
    assert!(
        review
            .files
            .iter()
            .any(|file| file.path == Path::new("sub"))
    );
    assert!(!marker.exists(), "load ran a submodule filter");
    workspace::summary(directory.path()).unwrap();
    assert!(!marker.exists(), "summary ran a submodule filter");
}

#[test]
fn signed_commits_run_no_verifier() {
    let directory = repository();
    let original = Command::new("git")
        .current_dir(directory.path())
        .args(["cat-file", "commit", "HEAD"])
        .output()
        .unwrap();
    assert!(original.status.success());
    let commit = String::from_utf8(original.stdout).unwrap();
    let signed = commit.replacen(
        "\n\n",
        "\ngpgsig -----BEGIN PGP SIGNATURE-----\n fake signature\n -----END PGP SIGNATURE-----\n\n",
        1,
    );
    let mut writer = Command::new("git")
        .current_dir(directory.path())
        .args(["hash-object", "-t", "commit", "-w", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(signed.as_bytes())
        .unwrap();
    let written = writer.wait_with_output().unwrap();
    assert!(written.status.success());
    let oid = String::from_utf8(written.stdout).unwrap();
    run_git(directory.path(), &["update-ref", "HEAD", oid.trim()]);
    let scripts = tempfile::tempdir().unwrap();
    let marker = scripts.path().join("verifier-marker");
    let verifier = scripts.path().join("verify");
    fs::write(
        &verifier,
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&verifier, fs::Permissions::from_mode(0o755)).unwrap();
    run_git(directory.path(), &["config", "log.showSignature", "true"]);
    run_git(
        directory.path(),
        &["config", "gpg.program", verifier.to_str().unwrap()],
    );

    let commits = compare::commits(directory.path(), None).unwrap();
    assert_eq!(commits[0].oid, oid.trim());
    assert_eq!(commits[0].subject, "initial");
    assert!(!marker.exists(), "log ran a signature verifier");
}

#[test]
fn vanished_targets_are_comparison_gone() {
    let directory = repository();
    let parent = tempfile::tempdir().unwrap();
    let removed = parent.path().join("removed");
    run_git(
        directory.path(),
        &[
            "worktree",
            "add",
            "-qb",
            "removed",
            removed.to_str().unwrap(),
        ],
    );
    run_git(
        directory.path(),
        &["worktree", "remove", removed.to_str().unwrap()],
    );
    for (target, reason) in [
        (
            CompareTarget::Branch {
                refname: "refs/heads/gone".into(),
            },
            "La rama gone ya no existe",
        ),
        (
            CompareTarget::Commit {
                oid: "0".repeat(40),
            },
            "El commit 0000000 ya no existe",
        ),
        (
            CompareTarget::Worktree {
                path: directory.path().join("gone"),
            },
            "El worktree gone ya no existe",
        ),
        (
            CompareTarget::Worktree { path: removed },
            "El worktree removed ya no existe",
        ),
    ] {
        match workspace::load_target(directory.path(), &target) {
            Err(OpenError::ComparisonGone(actual)) => assert_eq!(actual, reason),
            result => panic!("Se esperaba ComparisonGone: {result:?}"),
        }
    }
}

#[test]
fn real_git_failure_is_not_comparison_gone() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    let main_oid = head(directory.path());
    run_git(directory.path(), &["checkout", "-qb", "feat"]);
    commit_file(directory.path(), "feature.txt", b"feature\n", "feature");
    let main_object = directory
        .path()
        .join(".git/objects")
        .join(&main_oid[..2])
        .join(&main_oid[2..]);
    fs::remove_file(&main_object).unwrap();
    fs::write(main_object, b"corrupted commit object").unwrap();
    assert!(workspace::load(directory.path()).is_ok());
    for target in [
        CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        },
        CompareTarget::Commit { oid: main_oid },
    ] {
        let result = workspace::load_target(directory.path(), &target);
        assert!(matches!(result, Err(OpenError::Failed(_))), "{result:?}");
        assert!(!matches!(result, Err(OpenError::ComparisonGone(_))));
    }
}

#[test]
fn default_base_prefers_local_branch() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(
        directory.path(),
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    run_git(
        directory.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    assert_eq!(compare::default_base(directory.path()).unwrap(), None);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    assert_eq!(
        compare::default_base(directory.path()).unwrap().as_deref(),
        Some("refs/heads/main")
    );
    run_git(directory.path(), &["branch", "-D", "main"]);
    assert_eq!(
        compare::default_base(directory.path()).unwrap().as_deref(),
        Some("refs/remotes/origin/main")
    );
}

#[test]
fn commits_list_branch_range_capped() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(directory.path(), "file.txt", b"new\n", "new subject");
    for index in 0..104 {
        run_git(
            directory.path(),
            &["commit", "--allow-empty", "-qm", &format!("empty {index}")],
        );
    }
    let data = compare::menu_data(directory.path()).unwrap();
    assert_eq!(data.commits.len(), 100);
    assert_eq!(data.commits[0].subject, "empty 103");
    assert_eq!(data.commits[99].subject, "empty 4");
    assert_eq!(
        compare::find_commit(directory.path(), &head(directory.path())[..7])
            .unwrap()
            .unwrap()
            .subject,
        "empty 103"
    );
    assert!(
        compare::find_commit(directory.path(), "HEAD")
            .unwrap()
            .is_none()
    );
}

#[test]
fn commit_comparison_reads_a_recreated_staged_deletion() {
    let directory = repository();
    let base = head(directory.path());
    run_git(directory.path(), &["rm", "-q", "file.txt"]);
    fs::write(directory.path().join("file.txt"), b"recreated\n").unwrap();
    let review =
        workspace::load_target(directory.path(), &CompareTarget::Commit { oid: base }).unwrap();
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].status, ChangeKind::Modified);
    assert_eq!(
        review.files[0].content.as_deref(),
        Some(b"recreated\n".as_slice())
    );
}

#[test]
fn branch_listing_includes_origin_and_excludes_current_and_origin_head() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["branch", "feature"]);
    run_git(
        directory.path(),
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );
    run_git(
        directory.path(),
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    run_git(
        directory.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let branches = compare::branches(directory.path()).unwrap();
    let names: Vec<_> = branches
        .iter()
        .map(|branch| branch.short.as_str())
        .collect();
    assert_eq!(names, vec!["feature", "origin/feature", "origin/main"]);
    for index in 0..30 {
        run_git(
            directory.path(),
            &["branch", &format!("matching-{index:02}")],
        );
    }
    let data = compare::menu_data(directory.path()).unwrap();
    let groups = astreo::compare::menu::groups(&data, "matching");
    let branches = groups
        .iter()
        .find(|group| group.kind == astreo::compare::menu::GroupKind::Branches)
        .unwrap();
    assert_eq!(branches.items.len(), 20);
    assert_eq!(branches.hidden, 10);
    assert!(
        data.branches
            .iter()
            .all(|branch| branch.refname != "refs/heads/main"
                && branch.refname != "refs/remotes/origin/HEAD")
    );
}

#[test]
fn default_base_checks_origin_head_local_before_main_and_remote() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["branch", "trunk"]);
    run_git(
        directory.path(),
        &["update-ref", "refs/remotes/origin/trunk", "HEAD"],
    );
    run_git(
        directory.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    assert_eq!(
        compare::default_base(directory.path()).unwrap().as_deref(),
        Some("refs/heads/trunk")
    );
    run_git(directory.path(), &["branch", "-D", "trunk"]);
    assert_eq!(
        compare::default_base(directory.path()).unwrap().as_deref(),
        Some("refs/heads/main")
    );
    run_git(directory.path(), &["branch", "-D", "main"]);
    assert_eq!(
        compare::default_base(directory.path()).unwrap().as_deref(),
        Some("refs/remotes/origin/trunk")
    );
}

#[test]
fn hash_lookup_finds_an_older_commit_outside_the_branch_range() {
    let directory = repository();
    let older = head(directory.path());
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(directory.path(), "file.txt", b"new\n", "branch commit");
    let listed = compare::menu_data(directory.path()).unwrap();
    assert_eq!(listed.commits.len(), 1);
    assert_ne!(listed.commits[0].oid, older);
    let found = compare::find_commit(directory.path(), &older[..8].to_uppercase())
        .unwrap()
        .unwrap();
    assert_eq!(found.oid, older);
    assert_eq!(found.subject, "initial");
    assert!(
        compare::find_commit(directory.path(), "--output=/tmp/x")
            .unwrap()
            .is_none()
    );
    assert!(
        compare::find_commit(directory.path(), &"0".repeat(40))
            .unwrap()
            .is_none()
    );
}

#[test]
fn siblings_read_status_without_changing_files_or_index() {
    let directory = repository();
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::write(sibling.join("file.txt"), b"pending\n").unwrap();
    let index_output = git::run(&sibling, &["rev-parse", "--git-path", "index"]).unwrap();
    let index_relative = String::from_utf8(index_output).unwrap();
    let index = sibling.join(index_relative.trim());
    let before_index = fs::read(&index).unwrap();
    let before_modified = fs::metadata(&index).unwrap().modified().unwrap();
    let scan = compare::siblings(directory.path()).unwrap();
    assert!(scan.failures.is_empty());
    let siblings = scan.siblings;
    assert_eq!(siblings.len(), 1);
    assert_eq!(siblings[0].path, sibling.canonicalize().unwrap());
    assert_eq!(siblings[0].branch, "other");
    assert_eq!(
        siblings[0].changed,
        ["file.txt".into()].into_iter().collect()
    );
    assert_eq!(fs::read(&index).unwrap(), before_index);
    assert_eq!(
        fs::metadata(&index).unwrap().modified().unwrap(),
        before_modified
    );
    assert_eq!(fs::read(sibling.join("file.txt")).unwrap(), b"pending\n");
}

#[test]
fn worktree_candidates_include_committed_paths_from_both_heads() {
    let directory = repository();
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    commit_file(&sibling, "other-only.txt", b"other\n", "other");
    commit_file(directory.path(), "this-only.txt", b"this\n", "this");
    let review =
        workspace::load_target(directory.path(), &CompareTarget::Worktree { path: sibling })
            .unwrap();
    assert_eq!(review.files.len(), 2);
    assert_eq!(review.files[0].path, Path::new("other-only.txt"));
    assert_eq!(review.files[0].status, ChangeKind::Deleted);
    assert_eq!(review.files[1].path, Path::new("this-only.txt"));
    assert_eq!(review.files[1].status, ChangeKind::Added);
}

#[test]
fn worktree_comparison_reads_symlink_targets_as_bytes() {
    use std::os::unix::fs::symlink;
    let directory = repository();
    symlink("/outside/old", directory.path().join("link")).unwrap();
    run_git(directory.path(), &["add", "link"]);
    run_git(directory.path(), &["commit", "-qm", "link"]);
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::remove_file(directory.path().join("link")).unwrap();
    symlink("/outside/new", directory.path().join("link")).unwrap();
    let review =
        workspace::load_target(directory.path(), &CompareTarget::Worktree { path: sibling })
            .unwrap();
    assert_eq!(review.files.len(), 1);
    assert_eq!(
        review.files[0].content.as_deref(),
        Some(b"/outside/new".as_slice())
    );
    assert_eq!(review.files[0].stats.added, 1);
    assert_eq!(review.files[0].stats.removed, 1);
}

#[test]
fn worktree_comparison_enforces_size_limit_on_the_old_side() {
    let directory = repository();
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::File::create(sibling.join("file.txt"))
        .unwrap()
        .set_len(workspace::MAX_FILE_BYTES + 1)
        .unwrap();
    let review =
        workspace::load_target(directory.path(), &CompareTarget::Worktree { path: sibling })
            .unwrap();
    assert_eq!(review.files.len(), 1);
    assert!(matches!(
        review.files[0].body,
        astreo::review::model::FileBody::TooLarge { .. }
    ));
}

#[test]
fn identical_staged_content_is_omitted_from_comparisons_and_counts() {
    let directory = repository();
    let base = head(directory.path());
    fs::write(directory.path().join("file.txt"), b"staged\n").unwrap();
    run_git(directory.path(), &["add", "file.txt"]);
    fs::write(directory.path().join("file.txt"), b"old\n").unwrap();
    let target = CompareTarget::Commit { oid: base };
    assert!(
        workspace::load_target(directory.path(), &target)
            .unwrap()
            .files
            .is_empty()
    );
    assert_eq!(
        workspace::summary_for(directory.path(), &target).unwrap().0,
        0
    );
    assert!(workspace::load(directory.path()).unwrap().files.is_empty());
}

#[test]
fn worktree_comparison_does_not_follow_a_symlink_directory_on_the_other_side() {
    use std::os::unix::fs::symlink;
    let directory = repository();
    fs::create_dir(directory.path().join("folder")).unwrap();
    commit_file(
        directory.path(),
        "folder/file.txt",
        b"inside\n",
        "nested file",
    );
    let sibling_directory = tempfile::tempdir().unwrap();
    let sibling = sibling_directory.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::remove_dir_all(sibling.join("folder")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("file.txt"), b"outside\n").unwrap();
    symlink(outside.path(), sibling.join("folder")).unwrap();
    let review =
        workspace::load_target(directory.path(), &CompareTarget::Worktree { path: sibling })
            .unwrap();
    let nested = review
        .files
        .iter()
        .find(|file| file.path == Path::new("folder/file.txt"))
        .unwrap();
    assert_eq!(nested.status, ChangeKind::Added);
    assert_eq!(nested.stats.removed, 0);
    assert!(nested.text().unwrap().old_lines.is_empty());
}

#[test]
fn reload_keeps_comparison_target() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(directory.path(), "first.txt", b"first\n", "first");
    let target = CompareTarget::Branch {
        refname: "refs/heads/main".into(),
    };
    let review = workspace::load_target(directory.path(), &target).unwrap();
    commit_file(directory.path(), "second.txt", b"second\n", "second");
    let reloaded = workspace::reload(directory.path(), &review).unwrap();
    assert_eq!(reloaded.comparison.target, target);
    assert_eq!(reloaded.comparison.commits, Some(2));
    assert_eq!(reloaded.files.len(), 2);
}

#[test]
fn opening_a_worktree_starts_uncommitted() {
    use astreo::compare::{InstallOutcome, LoadPurpose, install_outcome, load_target_for};
    assert_eq!(
        load_target_for(&LoadPurpose::Open),
        CompareTarget::Uncommitted
    );
    assert_eq!(
        install_outcome(&LoadPurpose::Open, false),
        InstallOutcome::Reset
    );
}

#[test]
fn reload_reports_a_branch_that_was_removed() {
    let directory = repository();
    run_git(directory.path(), &["branch", "base"]);
    let review = workspace::load_target(
        directory.path(),
        &CompareTarget::Branch {
            refname: "refs/heads/base".into(),
        },
    )
    .unwrap();
    run_git(directory.path(), &["branch", "-D", "base"]);
    assert!(
        matches!(workspace::reload(directory.path(), &review), Err(OpenError::ComparisonGone(reason)) if reason.contains("base"))
    );
}

#[test]
fn unrelated_history_is_a_comparison_error() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    run_git(directory.path(), &["checkout", "--orphan", "unrelated"]);
    run_git(directory.path(), &["rm", "-rf", "."]);
    commit_file(directory.path(), "other.txt", b"other\n", "other root");
    run_git(directory.path(), &["checkout", "-q", "main"]);
    let target = CompareTarget::Branch {
        refname: "refs/heads/unrelated".into(),
    };
    assert!(
        matches!(workspace::load_target(directory.path(), &target), Err(OpenError::Failed(reason)) if reason.contains("no tiene historia en común"))
    );
}

#[test]
fn empty_new_and_deleted_files_stay_in_review() {
    let directory = repository();
    run_git(directory.path(), &["branch", "-M", "main"]);
    commit_file(directory.path(), "empty.txt", b"", "empty");
    fs::remove_file(directory.path().join("empty.txt")).unwrap();
    fs::create_dir(directory.path().join("pkg")).unwrap();
    fs::write(directory.path().join("pkg/__init__.py"), b"").unwrap();
    fs::write(directory.path().join(".gitkeep"), b"").unwrap();
    run_git(directory.path(), &["add", ".gitkeep"]);
    let review = workspace::load(directory.path()).unwrap();
    assert_eq!(review.comparison.target, CompareTarget::Uncommitted);
    let paths: Vec<_> = review
        .files
        .iter()
        .map(|file| file.path.as_path())
        .collect();
    assert_eq!(
        paths,
        [
            Path::new("pkg/__init__.py"),
            Path::new(".gitkeep"),
            Path::new("empty.txt")
        ]
    );
    assert_eq!(workspace::summary(directory.path()).unwrap().files, 3);
    let branch_directory = repository();
    run_git(branch_directory.path(), &["branch", "-M", "main"]);
    run_git(branch_directory.path(), &["checkout", "-qb", "feature"]);
    commit_file(branch_directory.path(), ".gitkeep", b"", "empty added file");
    let target = CompareTarget::Branch {
        refname: "refs/heads/main".into(),
    };
    let compared = workspace::load_target(branch_directory.path(), &target).unwrap();
    assert_eq!(compared.files.len(), 1);
    assert_eq!(compared.files[0].path, Path::new(".gitkeep"));
    assert_eq!(
        workspace::summary_for(branch_directory.path(), &target)
            .unwrap()
            .0,
        1
    );
}

#[test]
fn bare_and_broken_siblings_do_not_break_the_menu() {
    let directory = tempfile::tempdir().unwrap();
    let seed = repository();
    run_git(
        directory.path(),
        &["clone", "--bare", "-q", seed.path().to_str().unwrap(), "."],
    );
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    let broken = directory.path().join("broken");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "first", first.to_str().unwrap()],
    );
    run_git(&first, &["config", "user.email", "test@example.com"]);
    run_git(&first, &["config", "user.name", "Test"]);

    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "second", second.to_str().unwrap()],
    );
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "broken", broken.to_str().unwrap()],
    );
    let deleted = directory.path().join("deleted");
    run_git(
        directory.path(),
        &[
            "worktree",
            "add",
            "-qb",
            "deleted",
            deleted.to_str().unwrap(),
        ],
    );
    fs::remove_dir_all(&deleted).unwrap();
    fs::write(broken.join(".git"), "gitdir: /missing-astreo-git-dir\n").unwrap();
    let data = compare::menu_data(&first).unwrap();
    assert_eq!(data.siblings.len(), 1);
    assert_eq!(data.siblings[0].branch, "second");
    assert_eq!(data.failures.len(), 1);
    assert!(data.failures[0].starts_with("No se pudo leer el worktree broken:"));
}

#[test]
fn foreign_directory_is_not_compared() {
    let directory = repository();
    let parent = tempfile::tempdir().unwrap();
    let sibling = parent.path().join("other");
    run_git(
        directory.path(),
        &["worktree", "add", "-qb", "other", sibling.to_str().unwrap()],
    );
    fs::rename(&sibling, parent.path().join("moved")).unwrap();
    fs::create_dir(&sibling).unwrap();
    run_git(&sibling, &["init", "-q"]);
    let scan = compare::siblings(directory.path()).unwrap();
    assert!(scan.siblings.is_empty());
    assert_eq!(scan.failures.len(), 1);
    assert!(scan.failures[0].contains("ya no es de este repositorio"));
    let result =
        workspace::load_target(directory.path(), &CompareTarget::Worktree { path: sibling });
    assert!(
        matches!(result, Err(OpenError::ComparisonGone(reason)) if reason == "El worktree other ya no es de este repositorio")
    );
}
