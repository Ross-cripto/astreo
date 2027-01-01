use crate::{
    utils::plural,
    workspace::{
        SHORT_HASH_LENGTH, UNCOMMITTED_LABEL,
        compare::{
            BranchInfo, CommitInfo, CompareTarget, ComparisonLabel, MenuData, ResolvedComparison,
            Sibling,
        },
    },
};
use std::ops::Range;

pub const MAX_GROUP_ITEMS: usize = 20;

#[derive(Clone, Debug)]
pub enum MenuItem {
    Uncommitted,
    Base(BranchInfo),
    Worktree(usize),
    Branch(BranchInfo),
    Commit(CommitInfo),
    FoundCommit(CommitInfo),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupKind {
    Defaults,
    Worktrees,
    Branches,
    Commits,
    FoundCommit,
}

impl GroupKind {
    pub fn title(self) -> Option<&'static str> {
        match self {
            Self::Defaults => None,
            Self::Worktrees => Some("Otro worktree"),
            Self::Branches => Some("Ramas"),
            Self::Commits => Some("Desde un commit de esta rama"),
            Self::FoundCommit => Some("Commit"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MenuGroup {
    pub kind: GroupKind,
    pub items: Vec<MenuItem>,
    pub hidden: usize,
}

impl MenuItem {
    pub fn target(&self, data: &MenuData) -> Option<CompareTarget> {
        match self {
            Self::Uncommitted => Some(CompareTarget::Uncommitted),
            Self::Base(branch) | Self::Branch(branch) => Some(CompareTarget::Branch {
                refname: branch.refname.clone(),
            }),
            Self::Worktree(index) => {
                data.siblings
                    .get(*index)
                    .map(|sibling| CompareTarget::Worktree {
                        path: sibling.path.clone(),
                    })
            }
            Self::Commit(commit) | Self::FoundCommit(commit) => Some(CompareTarget::Commit {
                oid: commit.oid.clone(),
            }),
        }
    }

    pub fn label(&self, data: &MenuData) -> String {
        match self {
            Self::Uncommitted => UNCOMMITTED_LABEL.into(),
            Self::Base(branch) => base_label(branch),
            Self::Worktree(index) => data
                .siblings
                .get(*index)
                .map(|sibling| sibling.branch.clone())
                .unwrap_or_default(),
            Self::Branch(branch) => branch.short.clone(),
            Self::Commit(commit) | Self::FoundCommit(commit) => commit.subject.clone(),
        }
    }

    fn matches_target(&self, target: &CompareTarget) -> bool {
        match (self, target) {
            (Self::Uncommitted, CompareTarget::Uncommitted) => true,
            (Self::Base(branch) | Self::Branch(branch), CompareTarget::Branch { refname }) => {
                branch.refname == *refname
            }
            (Self::Commit(commit) | Self::FoundCommit(commit), CompareTarget::Commit { oid }) => {
                commit.oid == *oid
            }
            _ => false,
        }
    }
}

pub fn groups(data: &MenuData, query: &str) -> Vec<MenuGroup> {
    groups_with_found(data, query, None)
}

pub fn groups_with_found(
    data: &MenuData,
    query: &str,
    found: Option<&CommitInfo>,
) -> Vec<MenuGroup> {
    let query = query.trim();
    let mut result = Vec::new();
    let mut defaults = Vec::new();
    if matches_label(UNCOMMITTED_LABEL, query) {
        defaults.push(MenuItem::Uncommitted);
    }
    if let Some(base) = &data.base
        && matches_label(&base_label(base), query)
    {
        defaults.push(MenuItem::Base(base.clone()));
    }
    push_group(&mut result, GroupKind::Defaults, defaults);

    let worktrees = data
        .siblings
        .iter()
        .enumerate()
        .filter(|(_, sibling)| matches_label(&sibling.branch, query))
        .map(|(index, _)| MenuItem::Worktree(index))
        .collect();
    push_group(&mut result, GroupKind::Worktrees, worktrees);

    if !query.is_empty() {
        let branches = data
            .branches
            .iter()
            .filter(|branch| matches_label(&branch.short, query))
            .cloned()
            .map(MenuItem::Branch)
            .collect();
        push_group(&mut result, GroupKind::Branches, branches);
    }

    let commits = data
        .commits
        .iter()
        .filter(|commit| matches_commit(commit, query))
        .cloned()
        .map(MenuItem::Commit)
        .collect();
    push_group(&mut result, GroupKind::Commits, commits);

    if !query.is_empty()
        && let Some(found) = found
        && !data.commits.iter().any(|commit| commit.oid == found.oid)
    {
        push_group(
            &mut result,
            GroupKind::FoundCommit,
            vec![MenuItem::FoundCommit(found.clone())],
        );
    }
    result
}

pub fn match_range(label: &str, query: &str) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    let lowercase_label = label.to_lowercase();
    let lowercase_query = query.to_lowercase();
    let lowercase_start = lowercase_label.find(&lowercase_query)?;
    let lowercase_end = lowercase_start + lowercase_query.len();
    let mut lowercase_offset = 0;
    let mut original_start = None;
    for (original_offset, character) in label.char_indices() {
        let lowercase_length = character.to_lowercase().map(char::len_utf8).sum::<usize>();
        let next_lowercase_offset = lowercase_offset + lowercase_length;
        if next_lowercase_offset > lowercase_start && original_start.is_none() {
            original_start = Some(original_offset);
        }
        if next_lowercase_offset >= lowercase_end {
            return original_start.map(|start| start..original_offset + character.len_utf8());
        }
        lowercase_offset = next_lowercase_offset;
    }
    None
}

pub fn initial_highlight(groups: &[MenuGroup], current: &CompareTarget) -> Option<(usize, usize)> {
    first_highlight(groups, |item| !item.matches_target(current))
}

pub fn initial_highlight_with_data(
    groups: &[MenuGroup],
    current: &CompareTarget,
    data: &MenuData,
) -> Option<(usize, usize)> {
    first_highlight(groups, |item| {
        item.target(data).is_some_and(|target| target != *current)
    })
}

pub fn move_highlight(
    groups: &[MenuGroup],
    at: Option<(usize, usize)>,
    down: bool,
) -> Option<(usize, usize)> {
    let mut positions = Vec::new();
    for (group_index, group) in groups.iter().enumerate() {
        for item_index in 0..group.items.len() {
            positions.push((group_index, item_index));
        }
    }
    if positions.is_empty() {
        return None;
    }
    let Some(index) = positions.iter().position(|position| Some(*position) == at) else {
        if down {
            return positions.first().copied();
        }
        return positions.last().copied();
    };
    let next = if down {
        (index + 1) % positions.len()
    } else {
        (index + positions.len() - 1) % positions.len()
    };
    Some(positions[next])
}

pub fn plate_label(comparison: &ResolvedComparison) -> (String, String) {
    let prefix = match &comparison.target {
        CompareTarget::Uncommitted => return (String::new(), UNCOMMITTED_LABEL.into()),
        CompareTarget::Branch { .. } => "Toda la rama frente a",
        CompareTarget::Commit { .. } => "Desde",
        CompareTarget::Worktree { .. } => "Frente al worktree",
    };
    (prefix.into(), comparison.label.short_branch().into())
}

pub fn pending_label(target: &CompareTarget, siblings: &[Sibling]) -> (String, String, bool) {
    let label = match target {
        CompareTarget::Uncommitted => ComparisonLabel::Uncommitted,
        CompareTarget::Branch { refname } => ComparisonLabel::Branch(refname.clone()),
        CompareTarget::Commit { oid } => {
            ComparisonLabel::Commit(oid.chars().take(SHORT_HASH_LENGTH).collect())
        }
        CompareTarget::Worktree { path } => ComparisonLabel::Worktree(
            siblings
                .iter()
                .find(|sibling| &sibling.path == path)
                .map(|sibling| sibling.branch.clone())
                .unwrap_or_else(|| crate::utils::display_name(path)),
        ),
    };
    let comparison = ResolvedComparison {
        target: target.clone(),
        label,
        ..Default::default()
    };
    let (prefix, name) = plate_label(&comparison);
    (prefix, name, matches!(target, CompareTarget::Commit { .. }))
}

pub fn sidebar_header(comparison: &ResolvedComparison, files: usize) -> String {
    let files = plural(files, "archivo", "archivos");
    let label = comparison.label.short_branch();
    let commits = plural(comparison.commits.unwrap_or(0), "commit", "commits");
    match &comparison.target {
        CompareTarget::Uncommitted => format!("Cambios · {files}"),
        CompareTarget::Branch { .. } => format!("Rama · {files} · {commits}"),
        CompareTarget::Commit { .. } => format!("Desde {label} · {files} · {commits}"),
        CompareTarget::Worktree { .. } => format!("Frente a {label} · {files}"),
    }
}

pub fn empty_texts(comparison: &ResolvedComparison) -> (String, String) {
    let label = comparison.label.short_branch();
    match &comparison.target {
        CompareTarget::Uncommitted => (
            "Nada sin commitear".into(),
            "Los cambios que hagas aparecerán aquí.".into(),
        ),
        CompareTarget::Branch { .. } => (
            format!("Nada frente a {label}"),
            "Tu worktree no tiene diferencias con el punto de partida de esta rama.".into(),
        ),
        CompareTarget::Commit { .. } => (
            format!("Nada desde {label}"),
            "Tu worktree no tiene diferencias con este commit.".into(),
        ),
        CompareTarget::Worktree { .. } => (
            format!("Nada frente a {label}"),
            "Los dos worktrees tienen el mismo contenido.".into(),
        ),
    }
}

fn base_label(branch: &BranchInfo) -> String {
    format!("Toda la rama frente a {}", branch.short)
}

fn matches_label(label: &str, query: &str) -> bool {
    query.is_empty() || match_range(label, query).is_some()
}

fn matches_commit(commit: &CommitInfo, query: &str) -> bool {
    matches_label(&commit.subject, query) || commit.oid.starts_with(&query.to_lowercase())
}

fn push_group(groups: &mut Vec<MenuGroup>, kind: GroupKind, mut items: Vec<MenuItem>) {
    if items.is_empty() {
        return;
    }
    let hidden = items.len().saturating_sub(MAX_GROUP_ITEMS);
    items.truncate(MAX_GROUP_ITEMS);
    groups.push(MenuGroup {
        kind,
        items,
        hidden,
    });
}

fn first_highlight(
    groups: &[MenuGroup],
    eligible: impl Fn(&MenuItem) -> bool,
) -> Option<(usize, usize)> {
    for (group_index, group) in groups.iter().enumerate() {
        if let Some(item_index) = group.items.iter().position(&eligible) {
            return Some((group_index, item_index));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::compare::{ComparisonLabel, Sibling};
    use std::collections::HashSet;

    fn branch(short: &str) -> BranchInfo {
        BranchInfo {
            refname: format!("refs/heads/{short}"),
            short: short.into(),
            tip_time: 0,
        }
    }

    fn commit(index: usize) -> CommitInfo {
        CommitInfo {
            oid: format!("{index:040x}"),
            short: format!("{index:07x}"),
            time: 0,
            subject: format!("Cambio {index}"),
        }
    }

    fn data() -> MenuData {
        MenuData {
            base: Some(branch("main")),
            failures: Vec::new(),
            commits: (0..25).map(commit).collect(),
            branches: vec![branch("feature/search"), branch("origin/fix")],
            siblings: vec![Sibling {
                path: "/other".into(),
                branch: "feature/search".into(),
                changed: HashSet::new(),
            }],
        }
    }

    #[test]
    fn menu_groups_filter_cap_and_order() {
        let data = data();
        let all = groups(&data, "");
        assert_eq!(
            all.iter()
                .map(|group| group.kind.title())
                .collect::<Vec<_>>(),
            [
                None,
                Some("Otro worktree"),
                Some("Desde un commit de esta rama")
            ]
        );
        assert_eq!(all[0].items.len(), 2);
        assert_eq!(all[2].items.len(), MAX_GROUP_ITEMS);
        assert_eq!(all[2].hidden, 5);
        let searched = groups(&data, "SEARCH");
        assert_eq!(
            searched
                .iter()
                .map(|group| group.kind.title())
                .collect::<Vec<_>>(),
            [Some("Otro worktree"), Some("Ramas")]
        );
        assert!(matches!(searched[0].items[0], MenuItem::Worktree(0)));
        assert_eq!(groups(&data, "CAMBIO 24")[0].items.len(), 1);
        assert_eq!(
            groups(&data, &data.commits[24].oid[..38])[0].items.len(),
            20
        );
        assert!(groups(&data, "missing").is_empty());
        assert!(matches!(
            groups(&data, "Sin Commi")[0].items[0],
            MenuItem::Uncommitted
        ));
        assert!(matches!(
            groups(&data, "frente a MAIN")[0].items[0],
            MenuItem::Base(_)
        ));
        let mut many_branches = data.clone();
        many_branches.branches = (0..30)
            .map(|index| branch(&format!("matching-{index}")))
            .collect();
        let matching = groups(&many_branches, "matching");
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].kind, GroupKind::Branches);
        assert_eq!(matching[0].items.len(), 20);
        assert_eq!(matching[0].hidden, 10);
        let foreign = commit(100);
        let found = groups_with_found(&data, "0000064", Some(&foreign));
        assert_eq!(found.last().unwrap().kind.title(), Some("Commit"));
        assert!(matches!(
            found.last().unwrap().items[0],
            MenuItem::FoundCommit(_)
        ));
        assert!(
            !groups_with_found(&data, "0000000", Some(&data.commits[0]))
                .iter()
                .any(|group| group.kind == GroupKind::FoundCommit)
        );
    }

    #[test]
    fn menu_highlight_starts_after_current_and_wraps() {
        let data = data();
        let all = groups(&data, "");
        assert_eq!(
            initial_highlight(&all, &CompareTarget::Uncommitted),
            Some((0, 1))
        );
        assert_eq!(move_highlight(&all, Some((0, 0)), false), Some((2, 19)));
        assert_eq!(move_highlight(&all, Some((2, 19)), true), Some((0, 0)));
        assert_eq!(move_highlight(&all, Some((0, 1)), true), Some((1, 0)));
        assert_eq!(move_highlight(&all, None, true), Some((0, 0)));
        assert_eq!(move_highlight(&all, None, false), Some((2, 19)));
        assert_eq!(initial_highlight(&[], &CompareTarget::Uncommitted), None);
        let worktree_groups = groups(&data, "SEARCH");
        assert_eq!(
            initial_highlight_with_data(
                &worktree_groups,
                &CompareTarget::Worktree {
                    path: "/other".into()
                },
                &data
            ),
            Some((1, 0))
        );
        assert_eq!(
            worktree_groups[0].items[0].target(&data),
            Some(CompareTarget::Worktree {
                path: "/other".into()
            })
        );
        assert_eq!(MenuItem::Worktree(99).target(&data), None);
    }

    #[test]
    fn match_ranges_preserve_original_unicode_boundaries() {
        assert_eq!(match_range("RAMA árbol", "ÁRB"), Some(5..9));
        assert_eq!(match_range("İstanbul", "stan"), Some(2..6));
        assert_eq!(match_range("İstanbul", "i"), Some(0..2));
        assert_eq!(match_range("Árbol", "missing"), None);
        assert_eq!(match_range("Árbol", ""), None);
    }

    #[test]
    fn pending_labels_resolve_worktree_names_and_shorten_hashes() {
        let data = data();
        for (target, expected) in [
            (CompareTarget::Uncommitted, ("", "Sin commitear", false)),
            (
                CompareTarget::Branch {
                    refname: "refs/remotes/origin/feature".into(),
                },
                ("Toda la rama frente a", "origin/feature", false),
            ),
            (
                CompareTarget::Commit {
                    oid: "abcdef0123456789012345678901234567890123".into(),
                },
                ("Desde", "abcdef0", true),
            ),
            (
                CompareTarget::Worktree {
                    path: "/other".into(),
                },
                ("Frente al worktree", "feature/search", false),
            ),
            (
                CompareTarget::Worktree {
                    path: "/missing".into(),
                },
                ("Frente al worktree", "missing", false),
            ),
        ] {
            assert_eq!(
                pending_label(&target, &data.siblings),
                (expected.0.into(), expected.1.into(), expected.2)
            );
        }
    }

    #[test]
    fn labels_per_comparison() {
        let comparisons = [
            (
                CompareTarget::Uncommitted,
                ComparisonLabel::Uncommitted,
                None,
                ("", "Sin commitear"),
                "Cambios · 1 archivo",
                "Nada sin commitear",
            ),
            (
                CompareTarget::Branch {
                    refname: "refs/heads/main".into(),
                },
                ComparisonLabel::Branch("main".into()),
                Some(2),
                ("Toda la rama frente a", "main"),
                "Rama · 1 archivo · 2 commits",
                "Nada frente a main",
            ),
            (
                CompareTarget::Commit {
                    oid: "a".repeat(40),
                },
                ComparisonLabel::Commit("aaaaaaa".into()),
                Some(1),
                ("Desde", "aaaaaaa"),
                "Desde aaaaaaa · 1 archivo · 1 commit",
                "Nada desde aaaaaaa",
            ),
            (
                CompareTarget::Worktree {
                    path: "/other".into(),
                },
                ComparisonLabel::Worktree("feature".into()),
                None,
                ("Frente al worktree", "feature"),
                "Frente a feature · 1 archivo",
                "Nada frente a feature",
            ),
        ];
        for (target, label, commits, plate, sidebar, title) in comparisons {
            let comparison = ResolvedComparison {
                target,
                base: None,
                label,
                commits,
            };
            assert_eq!(plate_label(&comparison), (plate.0.into(), plate.1.into()));
            assert_eq!(sidebar_header(&comparison, 1), sidebar);
            let empty = empty_texts(&comparison);
            assert_eq!(empty.0, title);
            assert!(!empty.1.is_empty());
        }
    }
}
