use super::*;
use crate::{
    compare::{
        ComparisonEvent, IllegalComparisonTransition, InstallOutcome, menu, return_needed,
        state_of, transition,
    },
    ui::note_editor::NoteEditor,
    workspace::compare::{self as reader, CommitInfo, MenuData},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub(super) const SIBLING_REFRESH_INTERVAL: Duration = Duration::from_secs(10);

type SummaryResult = Result<(usize, crate::review::model::Stats), String>;

#[derive(Default)]
pub(crate) struct Counts {
    pub uncommitted: Option<SummaryResult>,
    pub base: Option<SummaryResult>,
    pub base_commits: Option<Result<usize, String>>,
    pub worktrees: HashMap<PathBuf, Result<WorktreeSummary, String>>,
}

pub(crate) enum OpenMenu {
    Compare {
        search: Entity<NoteEditor>,
        data: Option<Box<MenuData>>,
        counts: Box<Counts>,
        found: Option<CommitInfo>,
        query: String,
        highlight: Option<(usize, usize)>,
        return_focus: Option<WeakFocusHandle>,
        _observer: Subscription,
        scroll: ScrollHandle,
        highlight_worktree: bool,
    },
    Worktrees {
        focus: FocusHandle,
        highlight: usize,
        rows: Vec<(PathBuf, String)>,
        summaries: HashMap<PathBuf, Result<WorktreeSummary, String>>,
        return_focus: Option<WeakFocusHandle>,
        scroll: ScrollHandle,
    },
}

impl AstreoView {
    fn apply_comparison(
        &mut self,
        event: ComparisonEvent,
        target: CompareTarget,
    ) -> std::result::Result<(), IllegalComparisonTransition> {
        let next = transition(state_of(&self.comparison), event)?;
        debug_assert_eq!(next, state_of(&target));
        self.comparison = target;
        Ok(())
    }

    pub(super) fn install_loaded_comparison(
        &mut self,
        outcome: InstallOutcome,
        target: CompareTarget,
        notice: Option<String>,
    ) -> bool {
        match outcome {
            InstallOutcome::Reset => self.reset_comparison(),
            InstallOutcome::Apply(event) => {
                if let Err(error) = self.apply_comparison(event, target) {
                    self.notices.comparison = Some(error.to_string());
                    return false;
                }
                self.pending_comparison = None;
                self.invalidate_comparison_requests();
            }
        }
        self.notices.comparison = load_result_notice(notice.as_deref(), Ok(())).0;
        true
    }

    pub(super) fn set_failed_reload_notice(&mut self, vanished: &str, error: &str) {
        self.notices.comparison = load_result_notice(Some(vanished), Err(error)).0;
    }

    pub(super) fn comparison_load_failed(
        &mut self,
        vanished: Option<&str>,
        error: &str,
        cx: &mut Context<Self>,
    ) {
        self.pending_comparison = None;
        let (notice, restart) = load_result_notice(vanished, Err(error));
        self.notices.comparison = notice;
        if restart {
            self.start_live(cx);
            self.prepare_since_seen(cx);
        } else {
            self.notices.live = Some(LIVE_UNAVAILABLE_NOTICE.into());
        }
        cx.notify();
    }

    pub(super) fn reset_comparison(&mut self) {
        self.comparison = CompareTarget::Uncommitted;
        self.pending_comparison = None;
        self.invalidate_comparison_requests();
        self.open_menu = None;
        self.menu_error = None;
        self.siblings.clear();
        self.siblings_refreshed = None;
        self.notices.comparison = None;
        self.notices.siblings = None;
    }

    pub(super) fn invalidate_comparison_requests(&mut self) {
        self.requests.begin(RequestKind::Comparison);
        self.requests.begin(RequestKind::Menu);
        self.requests.begin(RequestKind::Counts);
        self.requests.begin(RequestKind::Siblings);
        self.requests.begin(RequestKind::CommitLookup);
        self.requests.begin(RequestKind::Reload);
    }

    pub(crate) fn return_uncommitted(&mut self, cx: &mut Context<Self>) {
        if return_needed(&self.comparison, self.pending_comparison.as_ref()) {
            self.choose(CompareTarget::Uncommitted, cx);
        }
    }

    pub(crate) fn choose(&mut self, target: CompareTarget, cx: &mut Context<Self>) {
        self.open_menu = None;
        if target == self.comparison && self.pending_comparison.is_none() {
            cx.notify();
            return;
        }
        self.notices.comparison = None;
        self.load_comparison(target, None, cx);
    }

    fn load_comparison(
        &mut self,
        target: CompareTarget,
        vanished: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.review() else { return };
        let path = review.worktree.clone();
        self.stop_live();
        self.pending_comparison = Some(target.clone());
        let request = self.requests.begin(RequestKind::Comparison);
        self.requests.begin(RequestKind::Reload);
        let fallback_reason = vanished.clone();
        let task = cx.background_executor().spawn(async move {
            if let Some(reason) = vanished {
                return workspace::load_target_in(&path, &CompareTarget::Uncommitted)
                    .map(|review| (review, Some(reason)));
            }
            workspace::load_target_in(&path, &target).map(|review| (review, None))
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |view, cx| {
                if !view.requests.is_latest(RequestKind::Comparison, request) {
                    return;
                }
                view.pending_comparison = None;
                match result {
                    Ok((review, reason)) => {
                        let event = if reason.is_some() {
                            ComparisonEvent::Vanished
                        } else if review.comparison.target == CompareTarget::Uncommitted {
                            ComparisonEvent::Returned
                        } else {
                            ComparisonEvent::Loaded
                        };
                        view.install_comparison(review, event, reason, cx);
                    }
                    Err(error) => {
                        view.comparison_load_failed(
                            fallback_reason.as_deref(),
                            &error.to_string(),
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn install_comparison(
        &mut self,
        review: ReviewSet,
        event: ComparisonEvent,
        notice: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.seen.is_none() {
            self.comparison_load_failed(None, "No se encontró el estado de archivos vistos", cx);
            return;
        }
        let open = self.shown_file().map(|file| file.path.clone());
        let target = review.comparison.target.clone();
        if state_of(&self.comparison) == crate::compare::ComparisonState::Uncommitted
            && target == CompareTarget::Uncommitted
        {
            debug_assert!(matches!(event, ComparisonEvent::Returned));
        } else if let Err(error) = self.apply_comparison(event, target) {
            self.comparison_load_failed(notice.as_deref(), &error.to_string(), cx);
            return;
        }
        self.requests.begin(RequestKind::Reload);
        self.notices.comparison = load_result_notice(notice.as_deref(), Ok(())).0;
        let Some(seen) = &self.seen else { return };
        let review = Arc::new(review);
        self.current_file = open
            .as_ref()
            .and_then(|path| review.files.iter().position(|file| &file.path == path))
            .unwrap_or(0);
        self.live = Some(LiveState::new(review.clone(), seen));
        self.notices.review = review.notice.clone();
        self.screen = Screen::Review(review);
        self.pending_comparison = None;
        self.current_section = 0;
        self.expanded.clear();
        self.since_seen = false;
        self.since_unavailable = None;
        self.since_display = None;
        self.since_cache.clear();
        self.since_loading = None;
        self.pill_outgoing = None;
        self.pill_epoch += 1;
        self.stop_live();
        self.notices.live = None;
        self.start_live(cx);
        self.rebuild_tree();
        self.rebuild_rows();
        self.request_notes_sync(cx);
        self.refresh_siblings(cx);
        cx.notify();
    }

    pub(super) fn comparison_vanished(&mut self, reason: String, cx: &mut Context<Self>) {
        if self.comparison == CompareTarget::Uncommitted {
            return;
        }
        self.notices.comparison = Some(format!("{reason}; vuelves a sin commitear"));
        self.load_comparison(CompareTarget::Uncommitted, Some(reason), cx);
    }

    pub(super) fn refresh_siblings(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review() else { return };
        let path = review.worktree.clone();
        let request = self.requests.begin(RequestKind::Siblings);
        self.siblings_refreshed = Some(Instant::now());
        let task = cx
            .background_executor()
            .spawn(async move { reader::siblings(&path) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |view, cx| {
                if !view.requests.is_latest(RequestKind::Siblings, request) {
                    return;
                }
                match result {
                    Ok(scan) => {
                        view.siblings = scan.siblings;
                        view.notices.siblings = sibling_notice(&scan.failures);
                    }
                    Err(error) => {
                        view.notices.siblings =
                            Some(format!("No se pudieron leer los otros worktrees: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn also_in(&self, path: &Path) -> Vec<&Sibling> {
        eligible_siblings(&self.siblings, &self.comparison, path)
    }

    pub(crate) fn compare_also_in(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<_> = self
            .also_in(path)
            .iter()
            .map(|sibling| sibling.path.clone())
            .collect();
        if paths.len() == 1 {
            window.focus(&self.focus);
            self.choose(
                CompareTarget::Worktree {
                    path: paths[0].clone(),
                },
                cx,
            );
        } else if paths.len() > 1 {
            if !matches!(self.open_menu, Some(OpenMenu::Compare { .. })) {
                self.toggle_compare_menu(window, cx);
            }
            if let Some(OpenMenu::Compare {
                highlight_worktree, ..
            }) = &mut self.open_menu
            {
                *highlight_worktree = true;
            }
            self.reset_menu_highlight();
            cx.notify();
        }
    }

    pub(crate) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let return_focus = match self.open_menu.take() {
            Some(OpenMenu::Compare { return_focus, .. })
            | Some(OpenMenu::Worktrees { return_focus, .. }) => return_focus,
            None => return,
        };
        self.requests.begin(RequestKind::Menu);
        self.requests.begin(RequestKind::Counts);
        self.requests.begin(RequestKind::CommitLookup);
        let focus = return_focus
            .and_then(|focus| focus.upgrade())
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&focus);
        cx.notify();
    }

    pub(crate) fn toggle_compare_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.open_menu, Some(OpenMenu::Compare { .. })) {
            self.close_menu(window, cx);
            return;
        }
        if self.review().is_none() {
            return;
        }
        self.close_menu(window, cx);
        self.menu_error = None;
        if let Some(notes) = &mut self.notes {
            notes.menu = None;
        }
        let return_focus = window.focused(cx).map(|focus| focus.downgrade());
        let search = cx.new(NoteEditor::search);
        let observer = cx.observe(&search, |view, _, cx| view.search_changed(cx));
        window.focus(&search.read(cx).focus_handle);
        self.open_menu = Some(OpenMenu::Compare {
            search,
            data: None,
            counts: Box::default(),
            found: None,
            query: String::new(),
            highlight: None,
            return_focus,
            _observer: observer,
            scroll: ScrollHandle::new(),
            highlight_worktree: false,
        });
        self.load_menu_data(cx);
        cx.notify();
    }

    pub(crate) fn toggle_worktree_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.open_menu, Some(OpenMenu::Worktrees { .. })) {
            self.close_menu(window, cx);
            return;
        }
        let Some(review) = self.review() else { return };
        self.close_menu(window, cx);
        self.menu_error = None;
        if let Some(notes) = &mut self.notes {
            notes.menu = None;
        }
        let return_focus = window.focused(cx).map(|focus| focus.downgrade());
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.open_menu = Some(OpenMenu::Worktrees {
            focus,
            highlight: 0,
            rows: vec![(review.worktree.clone(), review.branch.clone())],
            summaries: HashMap::new(),
            return_focus,
            scroll: ScrollHandle::new(),
        });
        self.load_menu_data(cx);
        cx.notify();
    }

    fn load_menu_data(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review() else { return };
        let path = review.worktree.clone();
        let request = self.requests.begin(RequestKind::Menu);
        let siblings_request = self.requests.begin(RequestKind::Siblings);
        self.siblings_refreshed = Some(Instant::now());
        let task = cx
            .background_executor()
            .spawn(async move { reader::menu_data(&path) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |view, cx| {
                if view
                    .requests
                    .is_latest(RequestKind::Siblings, siblings_request)
                {
                    match &result {
                        Ok(data) => {
                            view.siblings = data.siblings.clone();
                            view.notices.siblings = sibling_notice(&data.failures);
                        }
                        Err(error) => {
                            view.notices.siblings =
                                Some(format!("No se pudieron leer los otros worktrees: {error}"));
                        }
                    }
                }
                if !view.requests.is_latest(RequestKind::Menu, request) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(data) => {
                        let sibling_paths: Vec<_> = data
                            .siblings
                            .iter()
                            .map(|sibling| sibling.path.clone())
                            .collect();
                        let base = data.base.as_ref().map(|branch| CompareTarget::Branch {
                            refname: branch.refname.clone(),
                        });
                        match &mut view.open_menu {
                            Some(OpenMenu::Compare { data: current, .. }) => {
                                *current = Some(Box::new(data))
                            }
                            Some(OpenMenu::Worktrees { rows, .. }) => {
                                rows.truncate(1);
                                rows.extend(
                                    data.siblings
                                        .into_iter()
                                        .map(|sibling| (sibling.path, sibling.branch)),
                                );
                            }
                            None => return,
                        }
                        view.reset_menu_highlight();
                        view.load_menu_counts(base, sibling_paths, cx);
                    }
                    Err(error) => {
                        view.menu_error = Some(format!("No se pudo abrir el menú: {error}"))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_menu_counts(
        &mut self,
        base: Option<CompareTarget>,
        siblings: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.review() else { return };
        let path = review.worktree.clone();
        let current_summary = (review.comparison.target == CompareTarget::Uncommitted)
            .then(|| (review.files.len(), review.stats()));
        if let Some(OpenMenu::Compare { counts, .. }) = &mut self.open_menu {
            counts.uncommitted = current_summary.map(Ok);
        }
        let request = self.requests.begin(RequestKind::Counts);
        let task = cx.background_executor().spawn(async move {
            let uncommitted = current_summary.map(Ok).unwrap_or_else(|| {
                workspace::summary_for(&path, &CompareTarget::Uncommitted)
                    .map_err(|error| error.to_string())
            });
            let base_summary = base
                .as_ref()
                .map(|base| workspace::summary_for(&path, base).map_err(|error| error.to_string()));
            let base_commits = base.as_ref().map(|target| {
                reader::resolved_target(&path, target)
                    .and_then(|resolved| {
                        resolved
                            .commits
                            .ok_or_else(|| OpenError::Failed("Falta el número de commits".into()))
                    })
                    .map_err(|error| error.to_string())
            });
            let mut summaries = HashMap::new();
            for sibling in siblings {
                summaries.insert(
                    sibling.clone(),
                    workspace::summary(&sibling).map_err(|error| error.to_string()),
                );
            }
            (uncommitted, base_summary, base_commits, summaries)
        });
        cx.spawn(async move |entity, cx| {
            let (uncommitted, base, base_commits, summaries) = task.await;
            let _ = entity.update(cx, |view, cx| {
                if !view.requests.is_latest(RequestKind::Counts, request) {
                    return;
                }
                match &mut view.open_menu {
                    Some(OpenMenu::Compare { counts, .. }) => {
                        counts.uncommitted = Some(uncommitted);
                        counts.base = base;
                        counts.base_commits = base_commits;
                        counts.worktrees = summaries;
                    }
                    Some(OpenMenu::Worktrees {
                        summaries: current, ..
                    }) => *current = summaries,
                    None => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let Some(OpenMenu::Compare {
            search,
            query,
            found,
            ..
        }) = &mut self.open_menu
        else {
            return;
        };
        let next = search.read(cx).text().to_lowercase();
        if *query == next {
            return;
        }
        *query = next.clone();
        *found = None;
        self.menu_error = None;
        self.reset_menu_highlight();
        let request = self.requests.begin(RequestKind::CommitLookup);
        if !workspace::git::valid_hash_query(&next) {
            cx.notify();
            return;
        }
        let Some(review) = self.review() else { return };
        let path = review.worktree.clone();
        let task = cx
            .background_executor()
            .spawn(async move { reader::find_commit(&path, &next) });
        cx.spawn(async move |entity, cx| {
            let found_commit = task.await;
            let _ = entity.update(cx, |view, cx| {
                if !view.requests.is_latest(RequestKind::CommitLookup, request) {
                    return;
                }
                match found_commit {
                    Ok(found_commit) => {
                        if let Some(OpenMenu::Compare { found, .. }) = &mut view.open_menu {
                            *found = found_commit;
                        }
                    }
                    Err(error) => {
                        view.menu_error = Some(format!("No se pudo buscar el commit: {error}"))
                    }
                }
                view.reset_menu_highlight();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn menu_groups(&self) -> Vec<menu::MenuGroup> {
        match &self.open_menu {
            Some(OpenMenu::Compare {
                data: Some(data),
                query,
                found,
                ..
            }) => menu::groups_with_found(data, query, found.as_ref()),
            _ => Vec::new(),
        }
    }

    fn reset_menu_highlight(&mut self) {
        let groups = self.menu_groups();
        if let Some(OpenMenu::Compare {
            data: Some(data),
            highlight,
            highlight_worktree,
            scroll,
            ..
        }) = &mut self.open_menu
        {
            *highlight = if *highlight_worktree {
                groups
                    .iter()
                    .position(|group| group.kind == menu::GroupKind::Worktrees)
                    .map(|index| (index, 0))
            } else {
                menu::initial_highlight_with_data(&groups, &self.comparison, data)
            };
            *highlight_worktree = false;
            scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    pub(crate) fn hover_compare_item(&mut self, at: (usize, usize), cx: &mut Context<Self>) {
        if let Some(OpenMenu::Compare { highlight, .. }) = &mut self.open_menu {
            *highlight = Some(at);
        }
        cx.notify();
    }

    pub(crate) fn move_menu_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let groups = self.menu_groups();
        match &mut self.open_menu {
            Some(OpenMenu::Compare {
                highlight, scroll, ..
            }) => {
                *highlight = menu::move_highlight(&groups, *highlight, down);
                if let Some((group_index, row_index)) = *highlight {
                    let mut index = row_index + group_index;
                    for group in groups.iter().take(group_index) {
                        index += group.items.len()
                            + usize::from(group.kind.title().is_some())
                            + usize::from(group.hidden > 0);
                    }
                    index += usize::from(groups[group_index].kind.title().is_some());
                    scroll.scroll_to_item(index);
                }
            }
            Some(OpenMenu::Worktrees {
                highlight,
                rows,
                scroll,
                ..
            }) => {
                let count = rows.len() + 1;
                *highlight = if down {
                    (*highlight + 1) % count
                } else {
                    (*highlight + count - 1) % count
                };
                scroll.scroll_to_item(*highlight);
            }
            None => return,
        }
        cx.notify();
    }

    pub(crate) fn select_compare_item(
        &mut self,
        at: (usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = self.menu_groups();
        let target = match &self.open_menu {
            Some(OpenMenu::Compare {
                data: Some(data), ..
            }) => groups
                .get(at.0)
                .and_then(|group| group.items.get(at.1))
                .and_then(|item| item.target(data)),
            _ => None,
        };
        if let Some(target) = target {
            self.close_menu(window, cx);
            self.choose(target, cx);
        }
    }

    pub(crate) fn select_worktree_item(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(OpenMenu::Worktrees { rows, .. }) = &self.open_menu else {
            return;
        };
        let chosen = rows.get(index).map(|(path, _)| path.clone());
        self.close_menu(window, cx);
        if let Some(path) = chosen {
            if self.review().is_some_and(|review| review.worktree == path) {
                return;
            }
            cx.defer(move |app| open_path(path, OpenTarget::NewWindow, app));
        } else {
            prompt_folder(window, cx);
        }
    }

    pub(super) fn confirm_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.open_menu {
            Some(OpenMenu::Compare {
                highlight: Some(at),
                ..
            }) => self.select_compare_item(*at, window, cx),
            Some(OpenMenu::Worktrees { highlight, .. }) => {
                self.select_worktree_item(*highlight, window, cx)
            }
            _ => (),
        }
    }
}

const LIVE_UNAVAILABLE_NOTICE: &str = "En vivo no disponible. Pulsa ⌘R para reintentar";

fn load_result_notice(
    vanished: Option<&str>,
    result: std::result::Result<(), &str>,
) -> (Option<String>, bool) {
    match (vanished, result) {
        (Some(reason), Ok(())) => (Some(format!("{reason}; vuelves a sin commitear")), true),
        (Some(reason), Err(error)) => (
            Some(format!(
                "{reason}; no se pudo volver a sin commitear: {error}"
            )),
            false,
        ),
        (None, Ok(())) => (None, true),
        (None, Err(error)) => (Some(format!("No se pudo comparar: {error}")), true),
    }
}

fn sibling_notice(failures: &[String]) -> Option<String> {
    if failures.is_empty() {
        None
    } else {
        Some(failures.join(" · "))
    }
}

fn eligible_siblings<'a>(
    siblings: &'a [Sibling],
    target: &CompareTarget,
    path: &Path,
) -> Vec<&'a Sibling> {
    siblings
        .iter()
        .filter(|sibling| {
            sibling.changed.contains(path)
                && !matches!(target, CompareTarget::Worktree { path } if path == &sibling.path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CompareTarget, Sibling, eligible_siblings};
    use std::{collections::HashSet, path::Path};

    #[test]
    fn load_result_notice_table() {
        for (vanished, result, notice, restart) in [
            (
                Some("La rama main ya no existe"),
                Ok(()),
                Some("La rama main ya no existe; vuelves a sin commitear"),
                true,
            ),
            (
                Some("La rama main ya no existe"),
                Err("git falló"),
                Some("La rama main ya no existe; no se pudo volver a sin commitear: git falló"),
                false,
            ),
            (None, Ok(()), None, true),
            (
                None,
                Err("git falló"),
                Some("No se pudo comparar: git falló"),
                true,
            ),
        ] {
            let actual = super::load_result_notice(vanished, result);
            assert_eq!(actual, (notice.map(str::to_owned), restart));
        }
    }

    #[test]
    fn sibling_notice_joins_failures() {
        assert_eq!(super::sibling_notice(&[]), None);
        assert_eq!(
            super::sibling_notice(&["a".into(), "b".into()]),
            Some("a · b".into())
        );
    }

    #[test]
    fn also_in_excludes_compared_worktree() {
        let siblings = vec![
            Sibling {
                path: "/a".into(),
                branch: "a".into(),
                changed: HashSet::from(["file".into()]),
            },
            Sibling {
                path: "/b".into(),
                branch: "b".into(),
                changed: HashSet::from(["file".into()]),
            },
        ];
        let target = CompareTarget::Worktree { path: "/a".into() };
        let matching = eligible_siblings(&siblings, &target, Path::new("file"));
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].branch, "b");
        assert!(eligible_siblings(&siblings, &target, Path::new("unchanged")).is_empty());
    }
}
