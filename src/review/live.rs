use super::model::{CHANGED_LINES_PER_MINUTE, ReviewFile, ReviewSet};
use crate::{
    seen::{self, IllegalTransition, RecordMatch, ReviewEvent, ReviewState, SeenStore},
    utils::display_name,
    workspace::compare_paths,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct SidebarEntry {
    pub file: ReviewFile,
    pub departed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Qualifier {
    pub was_seen: bool,
    pub is_open: bool,
}
impl Qualifier {
    pub fn copy(self) -> String {
        let mut copy = String::new();
        if self.was_seen {
            copy.push_str(", que ya habías visto");
        }
        if self.is_open {
            copy.push_str(", que tienes abierto");
        }
        copy
    }
}

#[derive(Clone, Debug)]
pub struct PillContent {
    names: Vec<(PathBuf, Qualifier)>,
}
impl PillContent {
    pub fn from_names(names: Vec<(PathBuf, Qualifier)>) -> Self {
        Self { names }
    }
    pub fn more(&self) -> usize {
        self.names.len().saturating_sub(2)
    }
    pub fn text_parts(&self) -> Vec<PillText> {
        let mut parts = vec![PillText::plain("Cambió ")];
        for (index, (path, qualifier)) in self.names.iter().take(2).enumerate() {
            if index > 0 {
                parts.push(PillText::plain(if self.more() > 0 { ", " } else { " y " }));
            }
            parts.push(PillText {
                text: display_name(path),
                filename: true,
            });
            parts.push(PillText::plain(qualifier.copy()));
        }
        if self.more() > 0 {
            parts.push(PillText::plain(format!(
                " y {}",
                crate::utils::plural(self.more(), "más", "más")
            )));
        }
        parts
    }

    pub fn copy(&self) -> String {
        self.text_parts()
            .into_iter()
            .map(|part| part.text)
            .collect()
    }
}

pub struct PillText {
    pub text: String,
    pub filename: bool,
}

impl PillText {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            filename: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LiveState {
    pub review: Arc<ReviewSet>,
    pub display: Arc<ReviewSet>,
    pub entries: Vec<SidebarEntry>,
    pub states: HashMap<PathBuf, ReviewState>,
    pub arrivals: HashSet<PathBuf>,
    pub pill: Option<PillContent>,
    pub pinned: Option<ReviewFile>,
    pub pinned_state: Option<(PathBuf, ReviewState)>,
}

impl LiveState {
    pub fn new(review: Arc<ReviewSet>, seen: &SeenStore) -> Self {
        let entries = review
            .files
            .iter()
            .map(|file| SidebarEntry {
                file: file.clone(),
                departed: false,
            })
            .collect();
        let states = initial_states(&review, seen);
        Self {
            display: review.clone(),
            review,
            entries,
            states,
            arrivals: HashSet::new(),
            pill: None,
            pinned: None,
            pinned_state: None,
        }
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.file.path == path)
    }
    pub fn present_count(&self) -> usize {
        self.entries.iter().filter(|entry| !entry.departed).count()
    }
    pub fn state(&self, path: &Path) -> ReviewState {
        self.states
            .get(path)
            .copied()
            .unwrap_or(ReviewState::Pending)
    }

    pub fn display_review(&self) -> Arc<ReviewSet> {
        self.display.clone()
    }

    fn rebuild_display(&mut self) {
        let mut display = (*self.review).clone();
        display.files = self
            .entries
            .iter()
            .map(|entry| {
                self.pinned
                    .as_ref()
                    .filter(|file| file.path == entry.file.path)
                    .unwrap_or(&entry.file)
                    .clone()
            })
            .collect();
        self.display = Arc::new(display);
    }

    pub fn shown_state(&self, path: &Path) -> ReviewState {
        if self.pinned.as_ref().is_some_and(|file| file.path == path)
            && let Some((_, state)) = self
                .pinned_state
                .as_ref()
                .filter(|(pinned_path, _)| pinned_path == path)
        {
            return *state;
        }
        self.state(path)
    }

    pub fn refresh_open(&mut self) {
        self.pinned = None;
        self.pinned_state = None;
        self.rebuild_display();
    }

    pub fn rebuild_states(&mut self, seen: &SeenStore) {
        self.states = initial_states(&self.review, seen);
    }

    fn scan_state(&mut self, file: &ReviewFile, seen: &SeenStore) -> bool {
        let current = self.state(&file.path);
        let record = seen.record(&file.path);
        let derived = seen::derive(record, file.identity);
        if current != derived {
            let event = ReviewEvent::Scanned {
                matches_record: RecordMatch::for_record(record, file.identity),
            };
            match seen::transition(current, &event) {
                Ok(destination) => {
                    self.states.insert(file.path.clone(), destination);
                }
                Err(error) => {
                    eprintln!("Vistos: {current:?} + {event:?}: {error}");
                    return true;
                }
            }
        } else if !self.states.contains_key(&file.path) {
            self.states.insert(file.path.clone(), derived);
        }
        false
    }

    pub fn show_new(&mut self, open: Option<&Path>) -> Option<usize> {
        let destination = self.first_new(open);
        self.pill = None;
        if destination.is_some() {
            self.refresh_open();
        }
        destination
    }

    pub fn opened(&mut self, path: &Path) {
        if self.pinned.as_ref().is_some_and(|file| file.path == path) {
            return;
        }
        if self.pinned.as_ref().is_some_and(|file| file.path != path) {
            if let Some(pinned) = self.pinned.take()
                && self
                    .index_of(&pinned.path)
                    .is_some_and(|index| !self.entries[index].departed)
            {
                self.arrivals.insert(pinned.path);
            }
            self.pinned_state = None;
            self.rebuild_display();
        }
        if self.pinned.is_none() {
            self.pinned_state = Some((path.to_owned(), self.state(path)));
        }
        self.arrivals.remove(path);
        if let Some(pill) = &mut self.pill {
            pill.names.retain(|(name, _)| name != path);
            for (_, qualifier) in &mut pill.names {
                qualifier.is_open = false;
            }
            if pill.names.is_empty() {
                self.pill = None;
            }
        }
    }

    pub fn first_new(&self, open: Option<&Path>) -> Option<usize> {
        if let Some(index) = self.open_pin_index(open) {
            return Some(index);
        }
        self.entries
            .iter()
            .position(|entry| !entry.departed && self.arrivals.contains(&entry.file.path))
    }

    fn open_pin_index(&self, open: Option<&Path>) -> Option<usize> {
        let open = open?;
        let pinned = self.pinned.as_ref()?;
        if pinned.path != open {
            return None;
        }
        let index = self.index_of(open)?;
        if self.entries[index].departed {
            return None;
        }
        Some(index)
    }

    pub fn apply_mark(
        &mut self,
        path: &Path,
        event: &ReviewEvent,
    ) -> Result<Option<(usize, usize)>, IllegalTransition> {
        self.complete_mark(path, event, self.shown_state(path))
    }

    pub fn complete_mark(
        &mut self,
        path: &Path,
        event: &ReviewEvent,
        opened_state: ReviewState,
    ) -> Result<Option<(usize, usize)>, IllegalTransition> {
        let Some(index) = self.index_of(path) else {
            return Ok(None);
        };
        if self.entries[index].departed {
            return Ok(None);
        }
        let next = seen::transition(opened_state, event)?;
        self.states.insert(path.to_owned(), next);
        if self.pinned.as_ref().is_some_and(|file| file.path == path) {
            self.pinned_state = Some((path.to_owned(), next));
        }
        self.rebuild_display();
        if matches!(event, ReviewEvent::Unmark) {
            return Ok(None);
        }
        for offset in 1..self.entries.len() {
            let destination = (index + offset) % self.entries.len();
            let entry = &self.entries[destination];
            if !entry.departed && self.state(&entry.file.path).is_pending() {
                return Ok(Some((destination, 0)));
            }
        }
        Ok(None)
    }

    fn counts_toward_progress(&self, entry: &SidebarEntry) -> bool {
        !entry.departed
    }

    pub fn remaining_minutes(&self) -> usize {
        let lines: usize = self
            .entries
            .iter()
            .filter(|entry| {
                self.counts_toward_progress(entry) && !self.state(&entry.file.path).is_seen()
            })
            .map(|entry| entry.file.stats.added + entry.file.stats.removed)
            .sum();
        lines.div_ceil(CHANGED_LINES_PER_MINUTE)
    }

    pub fn seen_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| {
                self.counts_toward_progress(entry) && self.state(&entry.file.path).is_seen()
            })
            .count()
    }
}

fn initial_states(review: &ReviewSet, seen: &SeenStore) -> HashMap<PathBuf, ReviewState> {
    review
        .files
        .iter()
        .map(|file| {
            (
                file.path.clone(),
                seen::derive(seen.record(&file.path), file.identity),
            )
        })
        .collect()
}

pub fn merge(
    state: &LiveState,
    next: Arc<ReviewSet>,
    seen: &SeenStore,
    open: Option<&Path>,
) -> LiveState {
    let mut merged = state.clone();
    let mut names: HashMap<PathBuf, Qualifier> = state
        .pill
        .as_ref()
        .map(|pill| pill.names.iter().cloned().collect())
        .unwrap_or_default();
    let previous_entries: HashMap<&Path, &SidebarEntry> = state
        .entries
        .iter()
        .map(|entry| (entry.file.path.as_path(), entry))
        .collect();
    let mut rebuild_states = false;
    let base_changed = state.review.head_commit != next.head_commit
        || state.review.comparison.base != next.comparison.base;
    for file in &next.files {
        let previous = previous_entries.get(file.path.as_path()).copied();
        let changed = received_update(previous, file, base_changed);
        let current_state = state.state(&file.path);
        rebuild_states |= merged.scan_state(file, seen);
        if changed {
            let is_open = open == Some(file.path.as_path());
            if is_open {
                if merged.pinned.is_none() {
                    merged.pinned = previous.map(|entry| entry.file.clone());
                    merged.pinned_state = Some((file.path.clone(), state.shown_state(&file.path)));
                }
            } else {
                merged.arrivals.insert(file.path.clone());
            }
            let qualifier = names.entry(file.path.clone()).or_default();
            qualifier.was_seen |= current_state.is_seen();
            qualifier.is_open = is_open;
        }
    }
    merged.entries = entries_after_merge(state, &next);
    merged.pill = pill_for(names, &merged.entries, open);
    merged.review = next;
    if rebuild_states {
        merged.rebuild_states(seen);
    }
    merged.rebuild_display();
    merged
}

fn entries_after_merge(state: &LiveState, next: &ReviewSet) -> Vec<SidebarEntry> {
    let next_files: HashMap<&Path, &ReviewFile> = next
        .files
        .iter()
        .map(|file| (file.path.as_path(), file))
        .collect();
    let previous_paths: HashSet<&Path> = state
        .entries
        .iter()
        .map(|entry| entry.file.path.as_path())
        .collect();
    let additions: Vec<_> = next
        .files
        .iter()
        .filter(|file| !previous_paths.contains(file.path.as_path()))
        .map(|file| SidebarEntry {
            file: file.clone(),
            departed: false,
        })
        .collect();
    let mut additions = additions.into_iter().peekable();
    let mut entries = Vec::with_capacity(state.entries.len() + additions.len());
    for previous in &state.entries {
        let entry = match next_files.get(previous.file.path.as_path()) {
            Some(file) => SidebarEntry {
                file: (*file).clone(),
                departed: false,
            },
            None => SidebarEntry {
                file: previous.file.clone(),
                departed: true,
            },
        };
        while additions
            .peek()
            .is_some_and(|addition| compare_paths(&addition.file.path, &entry.file.path).is_lt())
        {
            if let Some(addition) = additions.next() {
                entries.push(addition);
            }
        }
        entries.push(entry);
    }
    entries.extend(additions);
    entries
}

fn pill_for(
    mut names: HashMap<PathBuf, Qualifier>,
    entries: &[SidebarEntry],
    open: Option<&Path>,
) -> Option<PillContent> {
    let mut ordered_names = Vec::new();
    if let Some(open) = open
        && let Some(qualifier) = names.remove(open)
    {
        ordered_names.push((open.to_owned(), qualifier));
    }
    for entry in entries {
        if let Some(qualifier) = names.remove(&entry.file.path) {
            ordered_names.push((entry.file.path.clone(), qualifier));
        }
    }
    if ordered_names.is_empty() {
        None
    } else {
        Some(PillContent::from_names(ordered_names))
    }
}

fn received_update(previous: Option<&SidebarEntry>, file: &ReviewFile, base_changed: bool) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    previous.departed
        || previous.file.identity != file.identity
        || previous.file.base_identity != file.base_identity
        || previous.file.status != file.status
        || base_changed
}

#[derive(Default)]
pub struct LiveRetry {
    retry_at: Option<u64>,
    pub notice: Option<String>,
}

pub const LIVE_RETRY_MS: u64 = 1500;

impl LiveRetry {
    pub fn waiting(&self, now: u64) -> bool {
        self.retry_at.is_some_and(|retry_at| now < retry_at)
    }

    pub fn needs_reload(&self) -> bool {
        self.retry_at.is_some()
    }

    pub fn failed(&mut self, now: u64, reason: impl std::fmt::Display) {
        self.retry_at = Some(now.saturating_add(LIVE_RETRY_MS));
        self.notice = Some(format!("En vivo: {reason}; se reintenta"));
    }

    pub fn succeeded(&mut self) {
        self.retry_at = None;
        self.notice = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        review::model::build_file,
        workspace::{
            compare::{CompareTarget, ComparisonLabel, ResolvedComparison},
            status::ChangeKind,
        },
    };

    fn review(files: Vec<ReviewFile>, comparison: ResolvedComparison) -> Arc<ReviewSet> {
        Arc::new(ReviewSet {
            worktree: "/repo".into(),
            repository: "/repo/.git".into(),
            branch: "feature".into(),
            head_commit: Some("head".into()),
            comparison,
            files,
            last_change: None,
            notice: None,
        })
    }

    fn file(path: &str, old: &str) -> ReviewFile {
        build_file(
            path.into(),
            ChangeKind::Modified,
            old.as_bytes().to_vec(),
            b"current\n".to_vec(),
        )
        .unwrap()
    }

    fn branch_comparison(base: &str) -> ResolvedComparison {
        ResolvedComparison {
            target: CompareTarget::Branch {
                refname: "refs/heads/main".into(),
            },
            base: Some(base.into()),
            label: ComparisonLabel::Branch("main".into()),
            commits: Some(1),
        }
    }

    #[test]
    fn old_side_update_announces_and_pins_seen_open_file() {
        let support = tempfile::tempdir().unwrap();
        let mut seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let original = file("a.rs", "first base\n");
        let updated = file("a.rs", "second base\n");
        assert_eq!(original.identity, updated.identity);
        seen.mark(
            &original.path,
            original.identity,
            original.content.as_deref(),
        )
        .unwrap();
        let initial = LiveState::new(
            review(vec![original.clone()], ResolvedComparison::default()),
            &seen,
        );
        let mut merged = merge(
            &initial,
            review(vec![updated.clone()], ResolvedComparison::default()),
            &seen,
            Some(Path::new("a.rs")),
        );
        assert_eq!(merged.review.files[0].base_identity, updated.base_identity);
        assert_eq!(
            merged.display_review().files[0].base_identity,
            original.base_identity
        );
        assert_eq!(
            merged.pinned.as_ref().unwrap().base_identity,
            original.base_identity
        );
        assert_eq!(merged.state(Path::new("a.rs")), ReviewState::Seen);
        assert_eq!(
            merged.pill.as_ref().unwrap().copy(),
            "Cambió a.rs, que ya habías visto, que tienes abierto"
        );
        assert!(!merged.arrivals.contains(Path::new("a.rs")));
        assert_eq!(merged.show_new(Some(Path::new("a.rs"))), Some(0));
        assert!(merged.pinned.is_none());
        assert!(merged.pill.is_none());
        assert_eq!(
            merged.display_review().files[0].base_identity,
            updated.base_identity
        );
    }

    #[test]
    fn old_side_update_of_closed_file_is_an_arrival() {
        let support = tempfile::tempdir().unwrap();
        let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let initial = LiveState::new(
            review(
                vec![file("a.rs", "first base\n")],
                ResolvedComparison::default(),
            ),
            &seen,
        );
        let updated = file("a.rs", "second base\n");
        let merged = merge(
            &initial,
            review(vec![updated.clone()], ResolvedComparison::default()),
            &seen,
            None,
        );
        assert!(merged.arrivals.contains(Path::new("a.rs")));
        assert!(merged.pinned.is_none());
        assert_eq!(merged.pill.as_ref().unwrap().copy(), "Cambió a.rs");
        assert_eq!(
            merged.display_review().files[0].base_identity,
            updated.base_identity
        );
    }

    #[test]
    fn comparison_base_move_announces_files_without_content_changes() {
        let support = tempfile::tempdir().unwrap();
        let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let files = vec![file("a.rs", "old\n"), file("b.rs", "old\n")];
        let initial = LiveState::new(
            review(files.clone(), branch_comparison("first-base")),
            &seen,
        );
        let next = review(files, branch_comparison("second-base"));
        assert_eq!(initial.review.head_commit, next.head_commit);
        let merged = merge(&initial, next, &seen, Some(Path::new("a.rs")));
        assert!(merged.pinned.is_some());
        assert!(!merged.arrivals.contains(Path::new("a.rs")));
        assert!(merged.arrivals.contains(Path::new("b.rs")));
        assert_eq!(
            merged.pill.as_ref().unwrap().copy(),
            "Cambió a.rs, que tienes abierto y b.rs"
        );
        assert_eq!(
            merged.review.comparison.base.as_deref(),
            Some("second-base")
        );
    }

    #[test]
    fn unchanged_comparison_reload_does_not_pin_or_announce() {
        let support = tempfile::tempdir().unwrap();
        let seen = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let initial = LiveState::new(
            review(vec![file("a.rs", "old\n")], branch_comparison("base")),
            &seen,
        );
        let merged = merge(
            &initial,
            initial.review.clone(),
            &seen,
            Some(Path::new("a.rs")),
        );
        assert!(merged.pinned.is_none());
        assert!(merged.pill.is_none());
        assert!(merged.arrivals.is_empty());
    }

    #[test]
    fn rejected_scan_keeps_the_current_state() {
        let support = tempfile::tempdir().unwrap();
        let store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let file = crate::review::model::build_file(
            "a".into(),
            crate::workspace::status::ChangeKind::Modified,
            b"old".to_vec(),
            b"new".to_vec(),
        )
        .unwrap();
        let review = review(vec![file.clone()], ResolvedComparison::default());
        let mut state = LiveState::new(review, &store);
        state
            .apply_mark(Path::new("a"), &ReviewEvent::Mark)
            .unwrap();
        state.scan_state(&file, &store);
        assert_eq!(state.state(Path::new("a")), ReviewState::Seen);
    }
}
