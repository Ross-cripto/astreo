use std::{fs, path::Path, process::Command};

pub fn run_git(directory: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .current_dir(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    run_git(directory.path(), &["init", "-q"]);
    run_git(
        directory.path(),
        &["config", "user.email", "test@example.com"],
    );
    run_git(directory.path(), &["config", "user.name", "Test"]);
    commit_file(directory.path(), "file.txt", b"old\n", "initial");
    directory
}

pub fn commit_file(directory: &Path, filename: &str, contents: &[u8], message: &str) {
    fs::write(directory.join(filename), contents).unwrap();
    run_git(directory, &["add", "--", filename]);
    run_git(directory, &["commit", "-qm", message]);
}
