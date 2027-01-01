pub mod compare;
pub mod git;
pub mod status;
pub mod watch;
pub mod worktrees;

use crate::{
    review::{
        diff::{count_changed_lines, count_lines},
        model::{FileBody, ReviewFile, ReviewSet, Stats, build_file, is_binary},
    },
    seen::ContentIdentity,
    utils::display_name,
};
use compare::{CompareTarget, ResolvedComparison};
use git::BlobResult;
use status::{ChangeKind, FileChange};
use std::{
    cmp::Ordering,
    collections::HashMap,
    fmt,
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub const SHORT_HASH_LENGTH: usize = 7;
pub const UNCOMMITTED_LABEL: &str = "Sin commitear";

pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_FILE_LINES: usize = 200_000;
const MAX_SCAN_ATTEMPTS: usize = 2;
const HEAD_CHANGED_NOTICE: &str = "HEAD cambió mientras se leía; pulsa ⌘R para recargar";

/// Opening failures choose the window's recovery screen without losing the requested path.
#[derive(Debug)]
pub enum OpenError {
    Missing(PathBuf),
    NotGit(PathBuf),
    GitMissing,
    /// A live reload resolved a different worktree than the one being watched.
    WorktreeChanged,
    ComparisonGone(String),
    Failed(String),
}

pub fn worktree_gone(path: &Path) -> OpenError {
    OpenError::ComparisonGone(format!("El worktree {} ya no existe", display_name(path)))
}

/// Inicio keeps counts without retaining highlighted files or review rows.
#[derive(Clone, Debug)]
pub struct WorktreeSummary {
    pub worktree: PathBuf,
    pub repository: PathBuf,
    pub branch: String,
    pub files: usize,
    pub stats: Stats,
    pub unreadable: usize,
    pub last_change: Option<SystemTime>,
    pub notice: Option<String>,
}

impl fmt::Display for OpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(formatter, "{} ya no existe", display_name(path)),
            Self::NotGit(path) => {
                write!(formatter, "{} no es un repositorio git", display_name(path))
            }
            Self::GitMissing => {
                formatter.write_str("Astreo necesita git (Xcode Command Line Tools)")
            }
            Self::WorktreeChanged => formatter.write_str("El worktree cambió"),
            Self::Failed(message) | Self::ComparisonGone(message) => formatter.write_str(message),
        }
    }
}
impl std::error::Error for OpenError {}
impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

pub(crate) fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(bytes).into()
}

pub(crate) fn trim_newline(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\n").unwrap_or(bytes)
}

pub(crate) fn path_has_newline(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().contains(&b'\n')
}

fn empty_head_blob() -> BlobResult {
    BlobResult::Contents(Vec::new())
}

pub fn compare_paths(left: &Path, right: &Path) -> Ordering {
    let mut left_components = left.components().peekable();
    let mut right_components = right.components().peekable();
    loop {
        match (left_components.next(), right_components.next()) {
            (Some(left_component), Some(right_component)) => {
                let left_directory = left_components.peek().is_some();
                let right_directory = right_components.peek().is_some();
                let directory_order = right_directory.cmp(&left_directory);
                if directory_order != Ordering::Equal {
                    return directory_order;
                }
                let name_order = left_component
                    .as_os_str()
                    .as_encoded_bytes()
                    .cmp(right_component.as_os_str().as_encoded_bytes());
                if name_order != Ordering::Equal {
                    return name_order;
                }
            }
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

pub fn classify_root_error(error: io::Error, directory: &Path) -> OpenError {
    let message = error.to_string();
    if error.kind() == io::ErrorKind::NotFound {
        if directory.exists() {
            return OpenError::GitMissing;
        }
        return OpenError::Missing(directory.to_owned());
    }
    if message.contains("xcode-select") || message.contains("developer tools") {
        return OpenError::GitMissing;
    }
    if message.contains("not a git repository") {
        return OpenError::NotGit(directory.to_owned());
    }
    if message.trim().is_empty() {
        return OpenError::Failed("git terminó con un error (código desconocido)".into());
    }
    OpenError::Failed(message)
}

enum OldSide {
    Head(Option<String>),
    Commit(String),
    Worktree(PathBuf),
}

struct WorkspaceInput {
    worktree: PathBuf,
    repository: PathBuf,
    branch: String,
    changes: Vec<FileChange>,
    head_commit: Option<String>,
    old: OldSide,
    comparison: ResolvedComparison,
    git: git::GitContext,
    last_change: Option<SystemTime>,
}

fn resolve_head(context: &git::GitContext) -> io::Result<Option<String>> {
    match context.run(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]) {
        Ok(output) => {
            let commit = String::from_utf8(output).map_err(io::Error::other)?;
            Ok(Some(commit.trim().to_owned()))
        }
        Err(head_error) => {
            let branch = context.run(&["rev-parse", "--symbolic-full-name", "HEAD"]);
            if branch.is_ok() {
                return Ok(None);
            }
            let status = context.run(&["status", "--porcelain=v2", "--branch"]);
            if let Ok(output) = status
                && output
                    .split(|byte| *byte == b'\n')
                    .any(|line| line == b"# branch.oid (initial)")
            {
                return Ok(None);
            }
            Err(head_error)
        }
    }
}

fn workspace_input(path: &Path) -> Result<WorkspaceInput, OpenError> {
    let directory = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    std::fs::metadata(directory).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            OpenError::Missing(directory.to_owned())
        } else {
            OpenError::from(error)
        }
    })?;
    let worktree =
        worktrees::root(directory).map_err(|error| classify_root_error(error, directory))?;
    let git = git::GitContext::new(&worktree)?;
    let head_commit = resolve_head(&git)?;
    let branch = worktrees::branch(&worktree)?;
    let repository = worktrees::common_directory(&worktree)?;
    let mut changes = status::parse_status(&git.run(&[
        "status",
        "--porcelain=v2",
        "-z",
        "--untracked-files=all",
    ])?)?;
    if head_commit.is_none() {
        for change in &mut changes {
            change.kind = ChangeKind::Added;
        }
    }
    changes.sort_by(|left, right| compare_paths(&left.path, &right.path));
    let last_change =
        worktrees::last_change(&worktree, changes.iter().map(|change| change.path.clone()));
    Ok(WorkspaceInput {
        worktree,
        repository,
        branch,
        changes,
        old: OldSide::Head(head_commit.clone()),
        comparison: ResolvedComparison::default(),
        head_commit,
        git,
        last_change,
    })
}

fn blob_contents(blob: BlobResult) -> Result<Vec<u8>, FileReadError> {
    match blob {
        BlobResult::Contents(bytes) => Ok(bytes),
        BlobResult::TooLarge { bytes } => Err(FileReadError::TooLarge { bytes }),
        BlobResult::Unreadable { reason } => Err(FileReadError::Unreadable { reason }),
    }
}

fn for_each_change(
    input: &WorkspaceInput,
    mut consume: impl FnMut(usize, &FileChange, BlobResult) -> io::Result<()>,
) -> io::Result<()> {
    if let OldSide::Worktree(other) = &input.old {
        for (index, change) in input.changes.iter().enumerate() {
            let old = if matches!(change.kind, ChangeKind::Added | ChangeKind::Untracked) {
                empty_head_blob()
            } else {
                match read_working_file(&other.join(&change.path), &ChangeKind::Modified) {
                    Ok(bytes) => BlobResult::Contents(bytes),
                    Err(FileReadError::TooLarge { bytes }) => BlobResult::TooLarge { bytes },
                    Err(error) => BlobResult::Unreadable {
                        reason: error.to_string(),
                    },
                }
            };
            consume(index, change, old)?;
        }
        return Ok(());
    }
    let commit = match &input.old {
        OldSide::Head(commit) => commit.as_deref(),
        OldSide::Commit(commit) => Some(commit.as_str()),
        OldSide::Worktree(_) => return Err(io::Error::other("El lado anterior no es un commit")),
    };
    let mut requested_indices = Vec::new();
    let mut paths = Vec::new();
    for (index, change) in input.changes.iter().enumerate() {
        if commit.is_none() || matches!(change.kind, ChangeKind::Added | ChangeKind::Untracked) {
            consume(index, change, empty_head_blob())?;
            continue;
        }
        let path = match &change.kind {
            ChangeKind::Renamed { from } => from,
            ChangeKind::Modified | ChangeKind::Deleted => &change.path,
            ChangeKind::Added | ChangeKind::Untracked => {
                return Err(io::Error::other(
                    "Un archivo nuevo no puede solicitar contenido de HEAD",
                ));
            }
        };
        requested_indices.push(index);
        paths.push(path.clone());
    }
    let Some(commit) = commit else {
        return Ok(());
    };
    git::head_contents(&input.git, commit, &paths, |requested_index, blob| {
        let index = requested_indices[requested_index];
        consume(index, &input.changes[index], blob)
    })
}

fn old_identity(input: &WorkspaceInput, change: &FileChange, old: &BlobResult) -> ContentIdentity {
    match old {
        BlobResult::Contents(bytes) => ContentIdentity::of(bytes),
        BlobResult::TooLarge { bytes } => {
            if let OldSide::Worktree(other) = &input.old
                && let Ok(identity) = metadata_identity(&other.join(&change.path), *bytes)
            {
                return identity;
            }
            ContentIdentity::metadata(*bytes, None)
        }
        BlobResult::Unreadable { reason } => ContentIdentity::of(reason.as_bytes()),
    }
}

fn is_unchanged_file(change: &FileChange, old: &[u8], new: &[u8]) -> bool {
    matches!(change.kind, ChangeKind::Modified) && old == new
}

fn file_contents(
    worktree: &Path,
    change: &FileChange,
    old: BlobResult,
) -> Result<(Vec<u8>, Vec<u8>), FileReadError> {
    let old = blob_contents(old)?;
    let new = read_working_file(&worktree.join(&change.path), &change.kind)?;
    Ok((old, new))
}

pub fn ensure_same_worktree(open: &Path, resolved: &Path) -> Result<(), OpenError> {
    if open.canonicalize()? != resolved.canonicalize()? {
        return Err(OpenError::WorktreeChanged);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum WorktreeCheck<'a> {
    Any,
    SameAs(&'a Path),
}

fn stable_scan<T>(
    path: &Path,
    mut analyze: impl FnMut(&WorkspaceInput) -> Result<T, OpenError>,
) -> Result<(T, Option<String>), OpenError> {
    stable_target_scan(
        path,
        &CompareTarget::Uncommitted,
        WorktreeCheck::Any,
        &mut analyze,
    )
}

fn stable_target_scan<T>(
    path: &Path,
    target: &CompareTarget,
    worktree_check: WorktreeCheck<'_>,
    mut analyze: impl FnMut(&WorkspaceInput) -> Result<T, OpenError>,
) -> Result<(T, Option<String>), OpenError> {
    for attempt in 0..MAX_SCAN_ATTEMPTS {
        let mut input = workspace_input(path)?;
        if let WorktreeCheck::SameAs(open) = worktree_check {
            ensure_same_worktree(open, &input.worktree)?;
        }
        let comparison = compare::prepare(&mut input, target)?;
        let input = WorkspaceInput {
            comparison,
            ..input
        };
        let result = analyze(&input)?;
        if resolve_head(&input.git)? == input.head_commit {
            return Ok((result, None));
        }
        if attempt + 1 == MAX_SCAN_ATTEMPTS {
            return Ok((result, Some(HEAD_CHANGED_NOTICE.to_owned())));
        }
    }
    Err(OpenError::Failed("No se pudo leer el worktree".into()))
}

pub fn load(path: &Path) -> Result<ReviewSet, OpenError> {
    load_target(path, &CompareTarget::Uncommitted)
}

pub fn load_target(path: &Path, target: &CompareTarget) -> Result<ReviewSet, OpenError> {
    scan_review(path, target, None, WorktreeCheck::Any)
}

/// Loads `target` for the worktree already open at `worktree`; a path that now
/// resolves to another worktree (for example an enclosing repository) is
/// `OpenError::WorktreeChanged`.
pub fn load_target_in(worktree: &Path, target: &CompareTarget) -> Result<ReviewSet, OpenError> {
    scan_review(worktree, target, None, WorktreeCheck::SameAs(worktree))
}

pub fn reload(path: &Path, previous: &ReviewSet) -> Result<ReviewSet, OpenError> {
    scan_review(
        path,
        &previous.comparison.target,
        Some(previous),
        WorktreeCheck::SameAs(&previous.worktree),
    )
}

fn scan_review(
    path: &Path,
    target: &CompareTarget,
    previous: Option<&ReviewSet>,
    worktree_check: WorktreeCheck<'_>,
) -> Result<ReviewSet, OpenError> {
    let (mut review, notice) = stable_target_scan(path, target, worktree_check, |input| {
        load_input(input, previous)
    })?;
    review.notice = notice;
    Ok(review)
}

fn load_input(
    input: &WorkspaceInput,
    previous: Option<&ReviewSet>,
) -> Result<ReviewSet, OpenError> {
    let previous_files: HashMap<&Path, &ReviewFile> = previous
        .filter(|previous| {
            previous.comparison.base == input.comparison.base
                && (input.comparison.target != CompareTarget::Uncommitted
                    || previous.head_commit == input.head_commit)
        })
        .map(|previous| {
            previous
                .files
                .iter()
                .map(|file| (file.path.as_path(), file))
                .collect()
        })
        .unwrap_or_default();
    let mut files: Vec<Option<ReviewFile>> = vec![None; input.changes.len()];
    for_each_change(input, |index, change, old| {
        let base_identity = old_identity(input, change, &old);
        let contents = file_contents(&input.worktree, change, old);
        let mut file = match contents {
            Ok((old, new)) => {
                if is_unchanged_file(change, &old, &new) {
                    return Ok(());
                }
                let identity = if excessive_line_count(&old, &new).is_some() {
                    metadata_identity(&input.worktree.join(&change.path), new.len() as u64)
                } else {
                    Ok(ContentIdentity::of(&new))
                };
                match identity {
                    Ok(identity) => {
                        if let Some(file) =
                            reusable_file(&previous_files, change, identity, base_identity)
                        {
                            file.clone()
                        } else {
                            let mut file =
                                build_file(change.path.clone(), change.kind.clone(), old, new)?;
                            file.identity = identity;
                            file
                        }
                    }
                    Err(error) => ReviewFile::placeholder(
                        change.path.clone(),
                        change.kind.clone(),
                        error.into_body(),
                    ),
                }
            }
            Err(error) => {
                let mut file = metadata_placeholder(&input.worktree, change, error);
                if let Some(previous) =
                    reusable_file(&previous_files, change, file.identity, base_identity)
                {
                    file = previous.clone();
                }
                file
            }
        };
        file.base_identity = base_identity;
        files[index] = Some(file);
        Ok(())
    })?;
    let files = files.into_iter().flatten().collect();
    Ok(ReviewSet {
        worktree: input.worktree.clone(),
        repository: input.repository.clone(),
        branch: input.branch.clone(),
        head_commit: input.head_commit.clone(),
        comparison: input.comparison.clone(),
        files,
        last_change: input.last_change,
        notice: None,
    })
}

fn metadata_identity(path: &Path, length: u64) -> Result<ContentIdentity, FileReadError> {
    let metadata = std::fs::symlink_metadata(path).map_err(unreadable_file)?;
    let modified = metadata.modified().map_err(unreadable_file)?;
    Ok(ContentIdentity::metadata(length, Some(modified)))
}

fn metadata_placeholder(worktree: &Path, change: &FileChange, error: FileReadError) -> ReviewFile {
    let mut file =
        ReviewFile::placeholder(change.path.clone(), change.kind.clone(), error.into_body());
    if let FileBody::TooLarge { bytes } = file.body {
        match metadata_identity(&worktree.join(&change.path), bytes) {
            Ok(identity) => file.identity = identity,
            Err(error) => {
                return ReviewFile::placeholder(
                    change.path.clone(),
                    change.kind.clone(),
                    error.into_body(),
                );
            }
        }
    }
    file
}

fn reusable_file<'a>(
    previous: &HashMap<&Path, &'a ReviewFile>,
    change: &FileChange,
    identity: ContentIdentity,
    base_identity: ContentIdentity,
) -> Option<&'a ReviewFile> {
    let file = *previous.get(change.path.as_path())?;
    if file.status == change.kind
        && file.identity == identity
        && file.base_identity == base_identity
    {
        Some(file)
    } else {
        None
    }
}

pub(crate) fn excessive_line_count(old: &[u8], new: &[u8]) -> Option<usize> {
    if is_binary(old) || is_binary(new) {
        return None;
    }
    let lines = count_lines(old).max(count_lines(new));
    if lines > MAX_FILE_LINES {
        return Some(lines);
    }
    None
}

fn line_stats(old: &[u8], new: &[u8]) -> Stats {
    if is_binary(old) || is_binary(new) {
        return Stats::default();
    }
    count_changed_lines(&String::from_utf8_lossy(old), &String::from_utf8_lossy(new))
}

pub fn summary(path: &Path) -> Result<WorktreeSummary, OpenError> {
    let (mut summary, notice) = stable_scan(path, summary_input)?;
    summary.notice = notice;
    Ok(summary)
}

pub fn summary_for(path: &Path, target: &CompareTarget) -> Result<(usize, Stats), OpenError> {
    let (summary, _) = stable_target_scan(path, target, WorktreeCheck::Any, summary_input)?;
    Ok((summary.files, summary.stats))
}

fn summary_input(input: &WorkspaceInput) -> Result<WorktreeSummary, OpenError> {
    let mut stats = Stats::default();
    let mut unreadable = 0;
    let mut files = 0;
    for_each_change(input, |_, change, old| {
        let full_path = input.worktree.join(&change.path);
        let contents = file_contents(&input.worktree, change, old);
        match contents {
            Ok((old, new)) => {
                if is_unchanged_file(change, &old, &new) {
                    return Ok(());
                }
                files += 1;
                if excessive_line_count(&old, &new).is_some() {
                    unreadable += 1;
                    return Ok(());
                }
                let counts = line_stats(&old, &new);
                stats.added += counts.added;
                stats.removed += counts.removed;
            }
            Err(error) => {
                files += 1;
                unreadable += 1;
                eprintln!("No se pudo leer {}: {error}", full_path.display());
            }
        }
        Ok(())
    })?;
    Ok(WorktreeSummary {
        worktree: input.worktree.clone(),
        repository: input.repository.clone(),
        branch: input.branch.clone(),
        files,
        stats,
        unreadable,
        last_change: input.last_change,
        notice: None,
    })
}

#[derive(Debug)]
pub enum FileReadError {
    TooLarge { bytes: u64 },
    Special,
    Unreadable { reason: String },
}

impl fmt::Display for FileReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => write!(
                formatter,
                "Archivo demasiado grande · {} MB",
                bytes.div_ceil(1024 * 1024)
            ),
            Self::Special => formatter.write_str("Archivo especial"),
            Self::Unreadable { reason } => formatter.write_str(reason),
        }
    }
}

impl FileReadError {
    fn into_body(self) -> FileBody {
        match self {
            Self::TooLarge { bytes } => FileBody::TooLarge { bytes },
            Self::Special => FileBody::Special,
            Self::Unreadable { reason } => FileBody::Unreadable { reason },
        }
    }
}

pub fn read_working_file(path: &Path, kind: &ChangeKind) -> Result<Vec<u8>, FileReadError> {
    if *kind == ChangeKind::Deleted {
        return Ok(Vec::new());
    }
    let link = std::fs::symlink_metadata(path).map_err(unreadable_file)?;
    if link.file_type().is_symlink() {
        // Git stores a symlink as its target path, so the target is what changed.
        let target = std::fs::read_link(path).map_err(unreadable_file)?;
        return Ok(target.as_os_str().as_encoded_bytes().to_vec());
    }
    // Non-blocking and no-follow, so a path swapped for a FIFO or a symlink after the
    // check above can neither block the load nor read outside the worktree.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc_flags::NONBLOCK | libc_flags::NOFOLLOW)
        .open(path)
        .map_err(unreadable_file)?;
    let metadata = file.metadata().map_err(unreadable_file)?;
    if !metadata.is_file() {
        return Err(FileReadError::Special);
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(FileReadError::TooLarge {
            bytes: metadata.len(),
        });
    }
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(unreadable_file)?;
    Ok(contents)
}

/// `open(2)` flags from macOS `<fcntl.h>`; the crate has no `libc` dependency.
pub(crate) mod libc_flags {
    pub const NONBLOCK: i32 = 0x0004;
    pub const NOFOLLOW: i32 = 0x0100;
}

fn unreadable_file(error: io::Error) -> FileReadError {
    FileReadError::Unreadable {
        reason: error.to_string(),
    }
}

pub fn load_background(path: PathBuf, app: &gpui::App) -> gpui::Task<Result<ReviewSet, OpenError>> {
    app.background_executor().spawn(async move { load(&path) })
}

#[cfg(test)]
mod tests {
    use super::git::fixtures::{repository, run_git};
    use super::*;

    #[test]
    fn metadata_failure_is_unreadable() {
        let directory = tempfile::tempdir().unwrap();
        let result = metadata_identity(&directory.path().join("missing"), 1);
        assert!(matches!(result, Err(FileReadError::Unreadable { reason }) if !reason.is_empty()));
        let change = FileChange {
            path: "missing".into(),
            kind: status::ChangeKind::Modified,
        };
        let placeholder = metadata_placeholder(
            directory.path(),
            &change,
            FileReadError::TooLarge {
                bytes: MAX_FILE_BYTES + 1,
            },
        );
        assert!(matches!(placeholder.body, FileBody::Unreadable { reason } if !reason.is_empty()));
    }

    #[test]
    fn line_count_matches_line_starts_without_allocating() {
        for (source, expected) in [
            ("", 0),
            ("a", 1),
            ("a\n", 1),
            ("\n\n", 2),
            ("a\r\nb\rc\nd", 4),
            ("a\r\n", 1),
            ("\r\n\r", 2),
        ] {
            assert_eq!(count_lines(source.as_bytes()), expected);
            assert_eq!(crate::review::diff::line_starts(source).len(), expected);
        }
    }

    #[test]
    fn line_limit_accepts_exactly_two_hundred_thousand_lines() {
        let bytes = "a\n".repeat(200_000).into_bytes();
        assert_eq!(excessive_line_count(&bytes, &bytes), None);
        assert_eq!(
            excessive_line_count(&[], &"a\n".repeat(200_001).into_bytes()),
            Some(200_001)
        );
    }

    #[test]
    fn stable_head_is_scanned_once() {
        let directory = repository();
        let mut attempts = 0;
        let (result, notice) = stable_scan(directory.path(), |_| {
            attempts += 1;
            Ok(attempts)
        })
        .unwrap();
        assert_eq!(result, 1);
        assert_eq!(attempts, 1);
        assert_eq!(notice, None);
    }

    #[test]
    fn moving_head_retries_once_without_notice_when_stable() {
        let directory = repository();
        let mut attempts = 0;
        let (result, notice) = stable_scan(directory.path(), |_| {
            attempts += 1;
            if attempts == 1 {
                run_git(
                    directory.path(),
                    &["commit", "--allow-empty", "-qm", "move HEAD"],
                );
            }
            Ok(attempts)
        })
        .unwrap();
        assert_eq!(result, 2);
        assert_eq!(attempts, 2);
        assert_eq!(notice, None);
    }

    #[test]
    fn repeatedly_moving_head_keeps_second_result_with_notice() {
        let directory = repository();
        let mut attempts = 0;
        let (result, notice) = stable_scan(directory.path(), |_| {
            attempts += 1;
            run_git(
                directory.path(),
                &["commit", "--allow-empty", "-qm", "move HEAD"],
            );
            Ok(attempts)
        })
        .unwrap();
        assert_eq!(result, 2);
        assert_eq!(attempts, 2);
        assert_eq!(
            notice.as_deref(),
            Some("HEAD cambió mientras se leía; pulsa ⌘R para recargar")
        );
    }
}
