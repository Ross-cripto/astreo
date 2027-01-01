use super::{SHORT_HASH_LENGTH, git, path_from_bytes, trim_newline};
use std::{
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub bare: bool,
}

fn git_text(directory: &Path, arguments: &[&str]) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&git::run(directory, arguments)?)
        .trim_end()
        .to_owned())
}

pub fn root(directory: &Path) -> io::Result<PathBuf> {
    let output = git::run(directory, &["rev-parse", "--show-toplevel"])?;
    std::fs::canonicalize(path_from_bytes(trim_newline(&output)))
}

pub fn branch(directory: &Path) -> io::Result<String> {
    let branch = git_text(directory, &["branch", "--show-current"])?;
    if branch.is_empty() {
        return git_text(directory, &["rev-parse", "--short", "HEAD"]);
    }
    Ok(branch)
}

pub fn list(directory: &Path) -> io::Result<Vec<Worktree>> {
    let output = git::run(directory, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktrees = Vec::new();
    let mut current: Option<Worktree> = None;
    for field in output.split(|byte| *byte == 0) {
        if let Some(path) = field.strip_prefix(b"worktree ") {
            if let Some(worktree) = current.take() {
                worktrees.push(worktree);
            }
            current = Some(Worktree {
                path: path_from_bytes(path),
                branch: String::new(),
                bare: false,
            });
        } else if field == b"bare" {
            if let Some(worktree) = &mut current {
                worktree.bare = true;
            }
        } else if let Some(branch) = field.strip_prefix(b"branch refs/heads/") {
            if let Some(worktree) = &mut current {
                worktree.branch = String::from_utf8_lossy(branch).into_owned();
            }
        } else if let Some(hash) = field.strip_prefix(b"HEAD ")
            && let Some(worktree) = &mut current
        {
            worktree.branch =
                String::from_utf8_lossy(&hash[..hash.len().min(SHORT_HASH_LENGTH)]).into_owned();
        }
    }
    if let Some(worktree) = current {
        worktrees.push(worktree);
    }
    Ok(worktrees)
}

pub fn last_change(directory: &Path, paths: impl Iterator<Item = PathBuf>) -> Option<SystemTime> {
    paths
        .filter_map(|path| {
            std::fs::symlink_metadata(directory.join(path))
                .ok()?
                .modified()
                .ok()
        })
        .max()
}

pub fn common_directory(directory: &Path) -> io::Result<PathBuf> {
    let output = git::run(directory, &["rev-parse", "--git-common-dir"])?;
    let path = path_from_bytes(trim_newline(&output));
    std::fs::canonicalize(directory.join(path))
}
