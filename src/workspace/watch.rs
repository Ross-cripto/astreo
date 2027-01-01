use super::{git, path_from_bytes, trim_newline};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

pub const POLL_MS: u64 = 100;
pub const QUIET_MS: u64 = 400;
pub const MAX_WAIT_MS: u64 = 1500;

#[derive(Default, Debug)]
pub struct Debounce {
    first: Option<u64>,
    last: u64,
}
impl Debounce {
    pub fn event(&mut self, now: u64) {
        self.first.get_or_insert(now);
        self.last = now;
    }
    pub fn fire(&mut self, now: u64) -> bool {
        let Some(first) = self.first else {
            return false;
        };
        if now.saturating_sub(self.last) >= QUIET_MS || now.saturating_sub(first) >= MAX_WAIT_MS {
            self.first = None;
            return true;
        }
        false
    }
}

#[derive(Default)]
struct Pending {
    debounce: Debounce,
    error: Option<String>,
}

pub struct WatchHandle {
    _watcher: RecommendedWatcher,
    pending: Arc<Mutex<Pending>>,
    started: Instant,
}

impl WatchHandle {
    pub fn tick(&self) -> io::Result<bool> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| io::Error::other("No se pudo leer el observador"))?;
        if let Some(error) = pending.error.take() {
            return Err(io::Error::other(error));
        }
        Ok(pending
            .debounce
            .fire(self.started.elapsed().as_millis() as u64))
    }
}

fn ignored_path(path: &Path, git_dirs: &[PathBuf], worktree: &Path) -> bool {
    if path.starts_with(worktree.join(".astreo")) {
        return true;
    }
    for directory in git_dirs {
        if let Ok(relative) = path.strip_prefix(directory) {
            let first = relative
                .components()
                .next()
                .map(|component| component.as_os_str());
            if first.is_some_and(|component| component == "objects" || component == "logs") {
                return true;
            }
            return relative
                .components()
                .any(|component| component.as_os_str().as_encoded_bytes().ends_with(b".lock"));
        }
    }
    false
}

pub fn watch(worktree: &Path) -> io::Result<WatchHandle> {
    let mut git_dirs = Vec::new();
    for argument in ["--git-dir", "--git-common-dir"] {
        let output = git::run(worktree, &["rev-parse", argument])?;
        let path = std::fs::canonicalize(worktree.join(path_from_bytes(trim_newline(&output))))?;
        if !git_dirs.contains(&path) {
            git_dirs.push(path);
        }
    }
    let pending = Arc::new(Mutex::new(Pending::default()));
    let callback_pending = pending.clone();
    let callback_dirs = git_dirs.clone();
    let callback_worktree = std::fs::canonicalize(worktree)?;
    let started = Instant::now();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        let Ok(mut pending) = callback_pending.lock() else {
            return;
        };
        match result {
            Ok(event) => {
                if event.paths.is_empty()
                    || !event
                        .paths
                        .iter()
                        .all(|path| ignored_path(path, &callback_dirs, &callback_worktree))
                {
                    pending.debounce.event(started.elapsed().as_millis() as u64);
                }
            }
            Err(error) => pending.error = Some(error.to_string()),
        }
    })
    .map_err(io::Error::other)?;
    watcher
        .watch(worktree, RecursiveMode::Recursive)
        .map_err(io::Error::other)?;
    for directory in git_dirs {
        watcher
            .watch(&directory, RecursiveMode::NonRecursive)
            .map_err(io::Error::other)?;
        let refs = directory.join("refs");
        if refs.try_exists()? {
            watcher
                .watch(&refs, RecursiveMode::Recursive)
                .map_err(io::Error::other)?;
        }
    }
    pending
        .lock()
        .map_err(|_| io::Error::other("No se pudo iniciar el observador"))?
        .debounce
        .event(0);
    Ok(WatchHandle {
        _watcher: watcher,
        pending,
        started,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_ignores_astreo_dir() {
        assert!(ignored_path(
            Path::new("/repo/.astreo/review.md"),
            &[],
            Path::new("/repo")
        ));
        assert!(!ignored_path(
            Path::new("/repo/src/a.rs"),
            &[],
            Path::new("/repo")
        ));
    }

    #[test]
    fn ignores_only_git_object_logs_and_locks() {
        let git_dirs = vec![PathBuf::from("/repo/.git"), PathBuf::from("/common")];
        for path in [
            "/repo/.git/objects/ab/cd",
            "/common/logs/HEAD",
            "/repo/.git/index.lock",
        ] {
            assert!(ignored_path(Path::new(path), &git_dirs, Path::new("/repo")));
        }
        for path in [
            "/repo/objects/a",
            "/repo/logs/a",
            "/repo/a.lock",
            "/repo/.git/HEAD",
            "/common/refs/heads/main",
            "/common/packed-refs",
        ] {
            assert!(!ignored_path(
                Path::new(path),
                &git_dirs,
                Path::new("/repo")
            ));
        }
    }
}
