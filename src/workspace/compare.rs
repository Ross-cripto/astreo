use super::{
    OldSide, OpenError, SHORT_HASH_LENGTH, UNCOMMITTED_LABEL, WorkspaceInput, compare_paths, git,
    path_from_bytes, read_working_file, resolve_head,
    status::{self, ChangeKind, FileChange},
    worktree_gone, worktrees,
};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
};

pub const MAX_MENU_COMMITS: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CompareTarget {
    #[default]
    Uncommitted,
    Branch {
        refname: String,
    },
    Commit {
        oid: String,
    },
    Worktree {
        path: PathBuf,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ComparisonLabel {
    #[default]
    Uncommitted,
    Branch(String),
    Commit(String),
    Worktree(String),
}

impl ComparisonLabel {
    pub fn short_branch(&self) -> &str {
        match self {
            Self::Uncommitted => UNCOMMITTED_LABEL,
            Self::Branch(refname) => short_branch(refname),
            Self::Commit(short) | Self::Worktree(short) => short,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedComparison {
    pub target: CompareTarget,
    pub base: Option<String>,
    pub label: ComparisonLabel,
    pub commits: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchInfo {
    pub refname: String,
    pub short: String,
    pub tip_time: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitInfo {
    pub oid: String,
    pub short: String,
    pub time: u64,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sibling {
    pub path: PathBuf,
    pub branch: String,
    pub changed: HashSet<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct MenuData {
    pub base: Option<BranchInfo>,
    pub commits: Vec<CommitInfo>,
    pub branches: Vec<BranchInfo>,
    pub siblings: Vec<Sibling>,
    pub failures: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SiblingScan {
    pub siblings: Vec<Sibling>,
    pub failures: Vec<String>,
}

fn short_branch(refname: &str) -> &str {
    refname
        .strip_prefix("refs/heads/")
        .or_else(|| refname.strip_prefix("refs/remotes/"))
        .unwrap_or(refname)
}

fn resolve_revision(worktree: &Path, revision: &str) -> io::Result<Option<String>> {
    git::verify_commit(worktree, revision)
}

pub fn default_base(worktree: &Path) -> io::Result<Option<String>> {
    let context = git::GitContext::new(worktree)?;
    if resolve_head(&context)?.is_none() {
        return Ok(None);
    }
    let current = worktrees::branch(worktree)?;
    let mut candidates = Vec::new();
    let origin_head = "refs/remotes/origin/HEAD";
    if git::verify_commit(worktree, origin_head)?.is_some() {
        let symbolic = git::run(
            worktree,
            &["rev-parse", "--symbolic-full-name", origin_head],
        )?;
        let symbolic = std::str::from_utf8(&symbolic)
            .map_err(io::Error::other)?
            .trim();
        if let Some(name) = symbolic.strip_prefix("refs/remotes/origin/") {
            candidates.push(format!("refs/heads/{name}"));
            candidates.extend(["refs/heads/main".into(), "refs/heads/master".into()]);
            candidates.push(format!("refs/remotes/origin/{name}"));
        }
    }
    if candidates.is_empty() {
        candidates.extend(["refs/heads/main".into(), "refs/heads/master".into()]);
    }
    candidates.extend([
        "refs/remotes/origin/main".into(),
        "refs/remotes/origin/master".into(),
    ]);
    for refname in candidates {
        if resolve_revision(worktree, &refname)?.is_some() {
            let base_branch = short_branch(&refname);
            if current == base_branch
                || base_branch.strip_prefix("origin/") == Some(current.as_str())
            {
                return Ok(None);
            }
            return Ok(Some(refname));
        }
    }
    Ok(None)
}

fn all_branches(worktree: &Path) -> io::Result<Vec<BranchInfo>> {
    let output = git::run(
        worktree,
        &[
            "for-each-ref",
            git::REF_FORMAT,
            "refs/heads",
            "refs/remotes/origin",
        ],
    )?;
    let mut branches = Vec::new();
    for line in output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let Some(separator) = line.iter().position(|byte| *byte == 0) else {
            return Err(io::Error::other("Referencia git incompleta"));
        };
        let refname = std::str::from_utf8(&line[..separator]).map_err(io::Error::other)?;
        if refname == "refs/remotes/origin/HEAD" || !git::valid_refname(refname) {
            continue;
        }
        let time = std::str::from_utf8(&line[separator + 1..])
            .map_err(io::Error::other)?
            .parse()
            .map_err(io::Error::other)?;
        branches.push(BranchInfo {
            refname: refname.into(),
            short: short_branch(refname).into(),
            tip_time: time,
        });
    }
    branches.sort_by(|left, right| {
        right
            .tip_time
            .cmp(&left.tip_time)
            .then_with(|| left.refname.cmp(&right.refname))
    });
    Ok(branches)
}

pub fn branches(worktree: &Path) -> io::Result<Vec<BranchInfo>> {
    let current = worktrees::branch(worktree)?;
    Ok(all_branches(worktree)?
        .into_iter()
        .filter(|branch| branch.refname != format!("refs/heads/{current}"))
        .collect())
}

fn next_field<'a>(fields: &mut impl Iterator<Item = &'a str>) -> io::Result<&'a str> {
    fields
        .next()
        .ok_or_else(|| io::Error::other("Commit incompleto"))
}

fn parse_commits(output: &[u8]) -> io::Result<Vec<CommitInfo>> {
    let mut commits = Vec::new();
    for record in output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        let record = std::str::from_utf8(record).map_err(io::Error::other)?;
        let mut fields = record.splitn(4, '\u{1f}');
        let oid = next_field(&mut fields)?;
        let short = next_field(&mut fields)?;
        let time = next_field(&mut fields)?.parse().map_err(io::Error::other)?;
        let subject = next_field(&mut fields)?;
        if !git::is_object_id(oid) {
            return Err(io::Error::other("Identificador de commit inválido"));
        }
        commits.push(CommitInfo {
            oid: oid.into(),
            short: short.into(),
            time,
            subject: subject.into(),
        });
    }
    Ok(commits)
}

fn head(worktree: &Path) -> io::Result<Option<String>> {
    resolve_head(&git::GitContext::new(worktree)?)
}

pub fn commits(worktree: &Path, base: Option<&str>) -> io::Result<Vec<CommitInfo>> {
    let Some(head) = head(worktree)? else {
        return Ok(Vec::new());
    };
    let revision = match base {
        Some(base) => {
            let tip = resolve_revision(worktree, base)?
                .ok_or_else(|| io::Error::other("La rama base ya no existe"))?;
            let merge_base = git::merge_base(worktree, &tip, &head)?.ok_or_else(|| {
                io::Error::other("La rama base no tiene historia en común con esta rama")
            })?;
            git::commit_range(&merge_base, &head)
        }
        None => head,
    };
    parse_commits(&git::run(
        worktree,
        &[
            "log",
            "--no-color",
            "-z",
            git::LOG_FORMAT,
            &git::menu_commit_limit(),
            &revision,
        ],
    )?)
}

pub fn find_commit(worktree: &Path, query: &str) -> io::Result<Option<CommitInfo>> {
    let query = query.to_lowercase();
    if !git::valid_hash_query(&query) {
        return Ok(None);
    }
    let Some(oid) = resolve_revision(worktree, &query)? else {
        return Ok(None);
    };
    let output = git::run(
        worktree,
        &[
            "log",
            "--no-color",
            "-z",
            git::LOG_FORMAT,
            "--max-count=1",
            &oid,
        ],
    )?;
    Ok(parse_commits(&output)?.into_iter().next())
}

fn changed_paths(worktree: &Path) -> io::Result<HashSet<PathBuf>> {
    let output = git::run(
        worktree,
        &["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    )?;
    let mut paths = HashSet::new();
    for change in status::parse_status(&output)? {
        paths.insert(change.path);
        if let ChangeKind::Renamed { from } = change.kind {
            paths.insert(from);
        }
    }
    Ok(paths)
}

enum RepositoryWorktree {
    Worktree(PathBuf),
    SelfWorktree,
    OtherRepository,
}

fn same_repository_worktree(
    input: &WorkspaceInput,
    candidate: &Path,
) -> io::Result<RepositoryWorktree> {
    let canonical = candidate.canonicalize()?;
    if canonical == input.worktree {
        return Ok(RepositoryWorktree::SelfWorktree);
    }
    if worktrees::common_directory(&canonical)? != input.repository
        || worktrees::root(&canonical)? != canonical
    {
        return Ok(RepositoryWorktree::OtherRepository);
    }
    Ok(RepositoryWorktree::Worktree(canonical))
}

fn sibling_failure(branch: &str, error: impl std::fmt::Display) -> String {
    format!("No se pudo leer el worktree {branch}: {error}")
}

pub fn siblings(worktree: &Path) -> io::Result<SiblingScan> {
    let input = super::workspace_input(worktree).map_err(io::Error::other)?;
    let mut scan = SiblingScan::default();
    for sibling in worktrees::list(worktree)? {
        if sibling.bare || sibling.path == input.worktree {
            continue;
        }
        let path = match same_repository_worktree(&input, &sibling.path) {
            Ok(RepositoryWorktree::Worktree(path)) => path,
            Ok(RepositoryWorktree::SelfWorktree) => continue,
            Ok(RepositoryWorktree::OtherRepository) => {
                scan.failures.push(sibling_failure(
                    &sibling.branch,
                    "ya no es de este repositorio",
                ));
                continue;
            }
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && matches!(sibling.path.try_exists(), Ok(false)) =>
            {
                continue;
            }
            Err(error) => {
                scan.failures.push(sibling_failure(&sibling.branch, error));
                continue;
            }
        };
        let result = changed_paths(&path).map(|changed| Sibling {
            path,
            branch: sibling.branch.clone(),
            changed,
        });
        match result {
            Ok(sibling) => scan.siblings.push(sibling),
            Err(error) => scan.failures.push(sibling_failure(&sibling.branch, error)),
        }
    }
    Ok(scan)
}

pub fn menu_data(worktree: &Path) -> io::Result<MenuData> {
    let base_ref = default_base(worktree)?;
    let all = all_branches(worktree)?;
    let base = all
        .iter()
        .find(|branch| Some(&branch.refname) == base_ref.as_ref())
        .cloned();
    let scan = siblings(worktree)?;
    Ok(MenuData {
        base,
        commits: commits(worktree, base_ref.as_deref())?,
        branches: branches(worktree)?,
        siblings: scan.siblings,
        failures: scan.failures,
    })
}

fn commit_count(worktree: &Path, base: &str, head: Option<&str>) -> io::Result<Option<usize>> {
    let Some(head) = head else {
        return Ok(None);
    };
    let range = git::commit_range(base, head);
    let output = git::run(worktree, &["rev-list", "--count", &range])?;
    Ok(Some(
        std::str::from_utf8(&output)
            .map_err(io::Error::other)?
            .trim()
            .parse()
            .map_err(io::Error::other)?,
    ))
}

pub fn resolved_target(
    worktree: &Path,
    target: &CompareTarget,
) -> Result<ResolvedComparison, OpenError> {
    let input = super::workspace_input(worktree)?;
    resolve(&input, target)
}

fn resolve(
    input: &WorkspaceInput,
    target: &CompareTarget,
) -> Result<ResolvedComparison, OpenError> {
    let (base, label) = match target {
        CompareTarget::Uncommitted => return Ok(ResolvedComparison::default()),
        CompareTarget::Branch { refname } => {
            if !git::valid_refname(refname) {
                return Err(OpenError::Failed(
                    "Nombre de referencia git no permitido".into(),
                ));
            }
            let tip = resolve_revision(&input.worktree, refname)?.ok_or_else(|| {
                OpenError::ComparisonGone(format!("La rama {} ya no existe", short_branch(refname)))
            })?;
            let head = input
                .head_commit
                .as_deref()
                .ok_or_else(|| OpenError::Failed("Esta rama todavía no tiene commits".into()))?;
            let base = git::merge_base(&input.worktree, &tip, head)?.ok_or_else(|| {
                OpenError::Failed(format!(
                    "{} no tiene historia en común con esta rama",
                    short_branch(refname)
                ))
            })?;
            (Some(base), ComparisonLabel::Branch(refname.clone()))
        }
        CompareTarget::Commit { oid } => {
            if !git::is_object_id(oid) {
                return Err(OpenError::Failed(
                    "Identificador de commit no permitido".into(),
                ));
            }
            let short = oid[..SHORT_HASH_LENGTH].to_owned();
            let base = resolve_revision(&input.worktree, oid)?.ok_or_else(|| {
                OpenError::ComparisonGone(format!("El commit {short} ya no existe"))
            })?;
            (Some(base), ComparisonLabel::Commit(short))
        }
        CompareTarget::Worktree { path } => {
            let candidate = same_repository_worktree(input, path).map_err(|error| {
                if error.kind() == io::ErrorKind::NotFound && matches!(path.try_exists(), Ok(false))
                {
                    worktree_gone(path)
                } else {
                    error.into()
                }
            })?;
            let other = match candidate {
                RepositoryWorktree::Worktree(path) => path,
                RepositoryWorktree::SelfWorktree | RepositoryWorktree::OtherRepository => {
                    return Err(OpenError::ComparisonGone(format!(
                        "El worktree {} ya no es de este repositorio",
                        crate::utils::display_name(path)
                    )));
                }
            };
            let sibling = worktrees::list(&input.worktree)?
                .into_iter()
                .find(|sibling| !sibling.bare && sibling.path == other)
                .ok_or_else(|| worktree_gone(path))?;
            return Ok(ResolvedComparison {
                target: CompareTarget::Worktree { path: other },
                base: None,
                label: ComparisonLabel::Worktree(sibling.branch),
                commits: None,
            });
        }
    };
    let commits = match &base {
        Some(base) => commit_count(&input.worktree, base, input.head_commit.as_deref())?,
        None => None,
    };
    Ok(ResolvedComparison {
        target: target.clone(),
        base,
        label,
        commits,
    })
}

pub(super) fn prepare(
    input: &mut WorkspaceInput,
    target: &CompareTarget,
) -> Result<ResolvedComparison, OpenError> {
    let comparison = resolve(input, target)?;
    match &comparison.target {
        CompareTarget::Uncommitted => {}
        CompareTarget::Branch { .. } | CompareTarget::Commit { .. } => {
            let base = comparison
                .base
                .as_deref()
                .ok_or_else(|| io::Error::other("Falta la base de comparación"))?;
            let output = input.git.run(&[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--name-status",
                "-z",
                "-M",
                base,
                "--",
            ])?;
            input.changes = include_untracked(parse_diff(&output)?, &input.changes);
            input.old = OldSide::Commit(base.into());
        }
        CompareTarget::Worktree { path } => {
            input.changes = worktree_changes(input, path)?;
            input.old = OldSide::Worktree(path.clone());
        }
    }
    input
        .changes
        .sort_by(|left, right| compare_paths(&left.path, &right.path));
    Ok(comparison)
}

fn include_untracked(mut changes: Vec<FileChange>, status: &[FileChange]) -> Vec<FileChange> {
    let mut indices: HashMap<PathBuf, usize> = changes
        .iter()
        .enumerate()
        .map(|(index, change)| (change.path.clone(), index))
        .collect();
    for change in status {
        if let Some(index) = indices.get(&change.path) {
            if changes[*index].kind == ChangeKind::Deleted && change.kind != ChangeKind::Deleted {
                changes[*index].kind = ChangeKind::Modified;
            }
        } else if change.kind == ChangeKind::Untracked {
            indices.insert(change.path.clone(), changes.len());
            changes.push(change.clone());
        }
    }
    changes
}

fn parse_diff(output: &[u8]) -> io::Result<Vec<FileChange>> {
    let mut fields = output.split(|byte| *byte == 0);
    let mut changes = Vec::new();
    while let Some(status) = fields.next().filter(|status| !status.is_empty()) {
        let first = fields
            .next()
            .filter(|path| !path.is_empty())
            .ok_or_else(|| io::Error::other("Diff sin ruta"))?;
        let (path, kind) = match status.first() {
            Some(b'M' | b'T' | b'U') => (path_from_bytes(first), ChangeKind::Modified),
            Some(b'A') => (path_from_bytes(first), ChangeKind::Added),
            Some(b'D') => (path_from_bytes(first), ChangeKind::Deleted),
            Some(b'R') => {
                let new = fields
                    .next()
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| io::Error::other("Rename sin destino"))?;
                (
                    path_from_bytes(new),
                    ChangeKind::Renamed {
                        from: path_from_bytes(first),
                    },
                )
            }
            _ => return Err(io::Error::other("Estado de diff no admitido")),
        };
        changes.push(FileChange { path, kind });
    }
    Ok(changes)
}

fn path_present(worktree: &Path, relative: &Path) -> io::Result<bool> {
    let mut full_path = worktree.to_path_buf();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        full_path.push(component);
        match std::fs::symlink_metadata(&full_path) {
            Ok(metadata) => {
                if components.peek().is_some() && !metadata.is_dir() {
                    return Ok(false);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

fn worktree_changes(input: &WorkspaceInput, other: &Path) -> io::Result<Vec<FileChange>> {
    let mut paths = changed_paths(&input.worktree)?;
    paths.extend(changed_paths(other)?);
    if let (Some(other_head), Some(this_head)) = (head(other)?, input.head_commit.as_deref()) {
        let output = input.git.run(&[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--name-only",
            "-z",
            &other_head,
            this_head,
            "--",
        ])?;
        for path in output
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            paths.insert(path_from_bytes(path));
        }
    }
    let mut changes = Vec::new();
    for path in paths {
        let old_path = other.join(&path);
        let new_path = input.worktree.join(&path);
        let old_present = path_present(other, &path)?;
        let new_present = path_present(&input.worktree, &path)?;
        let kind = match (old_present, new_present) {
            (false, false) => continue,
            (false, true) => ChangeKind::Added,
            (true, false) => ChangeKind::Deleted,
            (true, true) => {
                if let (Ok(old), Ok(new)) = (
                    read_working_file(&old_path, &ChangeKind::Modified),
                    read_working_file(&new_path, &ChangeKind::Modified),
                ) && old == new
                {
                    continue;
                }
                ChangeKind::Modified
            }
        };
        changes.push(FileChange { path, kind });
    }
    Ok(changes)
}
