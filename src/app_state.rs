mod compare;
mod notes;
pub(crate) use self::compare::{Counts, OpenMenu};
pub(crate) use self::notes::NotesPage;
pub use self::notes::{CapturedNotes, CapturedResult, NotesOutcome, persist_captured_notes};
use self::notes::{NoteRows, NotesState};
use crate::compare::{
    InstallOutcome, LoadPurpose, RequestIds, RequestKind, install_outcome, load_target_for,
};
use crate::notes::store::NoteStore;
use crate::workspace::compare::{CompareTarget, Sibling};
use crate::{
    recents::{Recent, Recents},
    review::{
        live::{self, LiveState, PillContent},
        model::{FileBody, ReviewFile, ReviewSet, Row, build_since_seen},
    },
    seen::{ContentIdentity, MarkEvent, ReviewEvent, ReviewState, SeenStore},
    ui::{self, theme::*},
    workspace::{self, OpenError, WorktreeSummary},
};
use gpui::{prelude::*, *};
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

actions!(
    astreo,
    [
        OpenFolder,
        Reload,
        NextSection,
        PreviousSection,
        ScrollUp,
        ScrollDown,
        CloseWindow,
        Quit,
        OpenHero,
        MarkSeen,
        ToggleSinceSeen,
        ShowNew,
        NewNote,
        NextNote,
        PreviousNote,
        SaveNote,
        NewLine,
        CancelNote,
        ToggleNotes,
        NotesUp,
        NotesDown,
        OpenNote,
        CloseNotes,
        CopyPrompt,
        ToggleCompareMenu,
        ToggleWorktreeMenu,
        CompareUncommitted,
        MenuUp,
        MenuDown,
        MenuConfirm,
        MenuClose
    ]
);

pub struct AppState {
    pub windows: Vec<WindowHandle<AstreoView>>,
    pub app_name: &'static str,
    pub recent_lock: Arc<Mutex<()>>,
    pub font_notice: Option<String>,
}
impl Global for AppState {}
impl AppState {
    pub fn new(app_name: &'static str) -> Self {
        Self {
            windows: Vec::new(),
            app_name,
            recent_lock: Arc::new(Mutex::new(())),
            font_notice: None,
        }
    }
}

pub enum Screen {
    Inicio { loaded: bool },
    Loading(PathBuf),
    Review(Arc<ReviewSet>),
    Error { path: PathBuf, error: OpenError },
}

#[derive(Clone, Copy)]
pub enum OpenTarget {
    Reuse(WindowHandle<AstreoView>),
    NewWindow,
}

#[derive(Default)]
struct Notices {
    review: Option<String>,
    live: Option<String>,
    seen: Option<String>,
    since_seen: Option<String>,
    prune: Option<String>,
    notes: Option<String>,
    notes_action: Option<String>,
    comparison: Option<String>,
    siblings: Option<String>,
}

impl Notices {
    fn joined(&self) -> Option<String> {
        let messages: Vec<_> = [
            &self.review,
            &self.live,
            &self.seen,
            &self.since_seen,
            &self.prune,
            &self.notes,
            &self.notes_action,
            &self.comparison,
            &self.siblings,
        ]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
        if messages.is_empty() {
            None
        } else {
            Some(messages.join(" · "))
        }
    }

    fn saved_mark(&mut self, store: &SeenStore, warning: Option<String>) {
        if store.persist {
            self.seen = warning;
        } else {
            self.seen = warning.or_else(|| store.notice.clone());
        }
    }
}

fn adopt_since_seen_store(
    current: &mut Option<SeenStore>,
    loaded: Option<SeenStore>,
    started_revision: usize,
    current_revision: usize,
) -> bool {
    if started_revision == current_revision
        && let Some(store) = loaded
    {
        *current = Some(store);
        return true;
    }
    false
}

/// Only `start_loading` calls `replace_stores` because only it replaces the notes and seen stores.
#[derive(Default)]
struct Generations {
    /// Guards note, seen and export callbacks until the window replaces their stores.
    store_generation: usize,
    /// Guards watcher and reload callbacks so a stopped live loop cannot update the view.
    live_generation: usize,
}

impl Generations {
    fn invalidate_live(&mut self) {
        self.live_generation += 1;
    }

    fn replace_stores(&mut self) {
        self.store_generation += 1;
        self.invalidate_live();
    }
}

pub struct AstreoView {
    pub screen: Screen,
    pub(crate) comparison: CompareTarget,
    pub(crate) pending_comparison: Option<CompareTarget>,
    requests: RequestIds,
    pub(crate) open_menu: Option<OpenMenu>,
    pub(crate) menu_error: Option<String>,
    pub(crate) siblings: Vec<Sibling>,
    siblings_refreshed: Option<std::time::Instant>,
    pub home: Vec<Arc<WorktreeSummary>>,
    pub unavailable_recents: Vec<(PathBuf, String)>,
    pub tree: Vec<ui::sidebar::TreeEntry>,
    pub horizontal_offset: Pixels,
    pub code_advance: Pixels,
    pub recents: Vec<Recent>,
    pub hour: u32,
    notices: Notices,
    mark_revision: usize,
    pub font_notice: Option<String>,
    pub current_file: usize,
    pub current_section: usize,
    pub rows: Arc<Vec<Row>>,
    row_body: Option<ReviewFile>,
    pub previous: bool,
    pub live: Option<LiveState>,
    pub since_seen: bool,
    pub pill_outgoing: Option<PillContent>,
    pub pill_epoch: usize,
    since_display: Option<ReviewFile>,
    seen: Option<SeenStore>,
    pub notes: Option<NotesState>,
    since_cache: SinceCache,
    since_loading: Option<(PathBuf, ContentIdentity)>,
    since_unavailable: Option<SinceKey>,
    since_generation: usize,
    mark_pending: bool,
    pending_live: Option<Arc<ReviewSet>>,
    live_task: Option<Task<()>>,
    pub list: ListState,
    pub focus: FocusHandle,
    pub collapsed: HashSet<PathBuf>,
    expanded: HashSet<usize>,
    generations: Generations,
    home_generation: Arc<AtomicUsize>,
    saved_scroll: Option<ListOffset>,
}

impl AstreoView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() && view.previous {
                view.set_previous(false, cx);
            }
            cx.notify();
        })
        .detach();
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |window, app| {
            entity
                .update(app, |view, cx| view.close_after_notes(window, cx))
                .unwrap_or(true)
        });
        cx.on_app_quit(|view, cx| view.finish_notes_on_quit(cx))
            .detach();
        let focus = cx.focus_handle();
        window.focus(&focus);
        let list = ListState::new(0, ListAlignment::Top, px(PANEL_HEADER_HEIGHT));
        list.set_scroll_handler(cx.listener(|view, event: &ListScrollEvent, _, cx| {
            if view.previous {
                return;
            }
            let section = view
                .rows
                .iter()
                .take(event.visible_range.start + 1)
                .rev()
                .find_map(|row| {
                    if let Row::SectionHeader(index) = row {
                        Some(*index)
                    } else {
                        None
                    }
                });
            if let Some(section) = section
                && view.current_section != section
            {
                view.current_section = section;
                cx.notify();
            }
        }));
        let (code_advance, font_notice) = code_advance(window);
        let font_notice = match (cx.global::<AppState>().font_notice.clone(), font_notice) {
            (Some(registration), Some(measurement)) => {
                Some(format!("{registration}\n{measurement}"))
            }
            (Some(message), None) | (None, Some(message)) => Some(message),
            (None, None) => None,
        };
        Self {
            screen: Screen::Inicio { loaded: false },
            comparison: CompareTarget::Uncommitted,
            pending_comparison: None,
            requests: RequestIds::default(),
            open_menu: None,
            menu_error: None,
            siblings: Vec::new(),
            siblings_refreshed: None,
            home: Vec::new(),
            unavailable_recents: Vec::new(),
            tree: Vec::new(),
            horizontal_offset: px(0.),
            code_advance,
            recents: Vec::new(),
            hour: 12,
            notices: Notices::default(),
            mark_revision: 0,
            font_notice,
            current_file: 0,
            current_section: 0,
            rows: Arc::new(Vec::new()),
            row_body: None,
            previous: false,
            live: None,
            since_seen: false,
            pill_outgoing: None,
            pill_epoch: 0,
            since_display: None,
            seen: None,
            notes: None,
            since_cache: SinceCache::default(),
            since_loading: None,
            since_unavailable: None,
            since_generation: 0,
            mark_pending: false,
            pending_live: None,
            live_task: None,
            list,
            focus,
            collapsed: HashSet::new(),
            expanded: HashSet::new(),
            generations: Generations::default(),
            home_generation: Arc::new(AtomicUsize::new(0)),
            saved_scroll: None,
        }
    }

    fn load_home(&mut self, cx: &mut Context<Self>) {
        if !self.shows_home() {
            return;
        }
        self.notices.review = None;
        let home_generation = self.home_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let current_path = self.review().map(|review| review.worktree.clone());
        load_home(
            cx.entity(),
            self.home_generation.clone(),
            home_generation,
            current_path,
            cx,
        );
    }

    fn shows_home(&self) -> bool {
        match &self.screen {
            Screen::Inicio { .. } | Screen::Error { .. } => true,
            Screen::Review(review) => review.files.is_empty(),
            Screen::Loading(_) => false,
        }
    }

    pub fn toggle_directory(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        self.rebuild_tree();
        cx.notify();
    }

    fn rebuild_tree(&mut self) {
        self.tree = self
            .review()
            .map(|review| ui::sidebar::tree_entries(&review, &self.collapsed))
            .unwrap_or_default();
    }

    pub fn review(&self) -> Option<Arc<ReviewSet>> {
        self.review_arc()
    }

    pub fn review_arc(&self) -> Option<Arc<ReviewSet>> {
        if let Some(live) = &self.live {
            return Some(live.display_review());
        }
        if let Screen::Review(review) = &self.screen {
            Some(Arc::clone(review))
        } else {
            None
        }
    }

    pub fn select(&mut self, file_index: usize, section_index: usize, cx: &mut Context<Self>) {
        let Some(review) = self.review() else { return };
        if file_index >= review.files.len() {
            return;
        }
        let entering = self.current_file != file_index;
        self.previous = false;
        let previous_pill = self.live.as_ref().and_then(|live| live.pill.clone());
        if entering {
            self.since_display = None;
            self.since_seen = false;
            self.since_loading = None;
            self.since_generation += 1;
        }
        if let Some(live) = &mut self.live {
            live.opened(&review.files[file_index].path);
        }
        self.update_pill(previous_pill, cx);
        if self.current_file != file_index {
            self.expanded.clear();
            self.horizontal_offset = px(0.);
        }
        self.current_file = file_index;
        self.current_section = section_index;
        self.replace_shown_body(cx);
        self.scroll_to_section();
        if entering {
            self.prepare_since_seen(cx);
        }
        cx.notify();
    }

    fn scroll_to_section(&mut self) {
        let count = self
            .shown_file()
            .and_then(|file| file.text().map(|body| body.sections.len()))
            .unwrap_or(0);
        self.current_section = self.current_section.min(count.saturating_sub(1));
        let target = self
            .rows
            .iter()
            .position(
                |row| matches!(row, Row::SectionHeader(index) if *index == self.current_section),
            )
            .unwrap_or(0);
        self.list.scroll_to(ListOffset {
            item_ix: target,
            offset_in_item: px(0.),
        });
    }

    pub fn expand_fold(&mut self, start: usize, cx: &mut Context<Self>) {
        let scroll = self.list.logical_scroll_top();
        self.expanded.insert(start);
        self.rebuild_rows();
        self.list.scroll_to(scroll);
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let file = self.shown_file().cloned();
        let rows = body_rows(
            file.as_ref(),
            self.previous,
            &self.expanded,
            &self.note_rows(),
        );
        self.row_body = file;
        self.list.reset(rows.len());
        self.rows = Arc::new(rows);
    }

    fn replace_shown_body(&mut self, cx: &mut Context<Self>) {
        let next = self.shown_file().cloned();
        let (rows, scroll) = replaced_body_rows(
            self.row_body.as_ref(),
            &self.rows,
            next.as_ref(),
            self.previous,
            &self.expanded,
            self.list.logical_scroll_top(),
            &self.note_rows(),
        );
        let section_count = next
            .as_ref()
            .and_then(ReviewFile::text)
            .map_or(0, |text| text.sections.len());
        self.current_section = self.current_section.min(section_count.saturating_sub(1));
        self.row_body = next;
        self.list.reset(rows.len());
        self.rows = Arc::new(rows);
        self.list.scroll_to(scroll);
        cx.notify();
    }

    pub fn set_previous(&mut self, previous: bool, cx: &mut Context<Self>) {
        if self.previous == previous {
            return;
        }
        let Some(file) = self.shown_file() else {
            return;
        };
        let Some(text) = file.text() else { return };
        let scroll = self.list.logical_scroll_top();
        let target = if previous {
            let anchor = self
                .rows
                .iter()
                .skip(scroll.item_ix)
                .find_map(|row| match row {
                    Row::Line(index) => text.lines.get(*index).and_then(|line| line.old_number),
                    Row::Ghost(index) => text.old_lines.get(*index).map(|line| line.number),
                    Row::GhostFragment(index) => {
                        text.lines.get(*index).and_then(|line| line.old_number)
                    }
                    _ => None,
                })
                .unwrap_or(text.old_lines.len().max(1));
            self.saved_scroll = Some(scroll);
            ListOffset {
                item_ix: anchor.saturating_sub(1),
                offset_in_item: px(0.),
            }
        } else {
            self.saved_scroll.take().unwrap_or(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            })
        };
        self.previous = previous;
        self.replace_shown_body(cx);
        self.list.scroll_to(ListOffset {
            item_ix: target.item_ix.min(self.rows.len().saturating_sub(1)),
            offset_in_item: target.offset_in_item,
        });
        cx.notify();
    }

    fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.loading_since_seen() {
            return;
        }
        let Some(review) = self.review() else { return };
        let count = self
            .shown_file()
            .and_then(|file| file.text().map(|body| body.sections.len()))
            .unwrap_or(0);
        if let Some((file, section)) = review.section_destination_with_count(
            self.current_file,
            self.current_section,
            forward,
            count,
        ) {
            self.select(file, section, cx);
        }
    }

    fn scroll(&mut self, down: bool, cx: &mut Context<Self>) {
        let mut offset = self.list.logical_scroll_top();
        offset.item_ix = if down {
            (offset.item_ix + 1).min(self.rows.len().saturating_sub(1))
        } else {
            offset.item_ix.saturating_sub(1)
        };
        self.list.scroll_to(offset);
        cx.notify();
    }

    pub fn open_hero(&mut self, _: &OpenHero, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Inicio { .. })
            && let Some(hero) = ui::inicio::changed_worktrees(self).first()
        {
            let path = hero.worktree.clone();
            let target = self.open_target(window);
            cx.defer(move |app| open_path(path, target, app));
        }
    }

    pub fn open_target(&self, window: &Window) -> OpenTarget {
        if matches!(self.screen, Screen::Inicio { .. } | Screen::Error { .. })
            && let Some(handle) = root_handle(window)
        {
            return OpenTarget::Reuse(handle);
        }
        OpenTarget::NewWindow
    }

    pub fn shown_file(&self) -> Option<&ReviewFile> {
        let review = if let Some(live) = &self.live {
            &live.display
        } else if let Screen::Review(review) = &self.screen {
            review
        } else {
            return None;
        };
        let file = review.files.get(self.current_file)?;
        let shown = self
            .live
            .as_ref()
            .and_then(|live| live.pinned.as_ref())
            .filter(|pinned| pinned.path == file.path)
            .unwrap_or(file);
        if self.since_seen
            && let Some(cached) = self
                .since_display
                .as_ref()
                .filter(|file| file.path == shown.path && file.identity == shown.identity)
                .or_else(|| {
                    self.since_cache
                        .get(&(shown.path.clone(), shown.identity))
                        .and_then(Option::as_ref)
                })
        {
            return Some(cached);
        }
        Some(shown)
    }

    fn display_notice(&self) -> Option<String> {
        self.notices.joined()
    }

    pub fn loading_since_seen(&self) -> bool {
        self.since_loading.is_some()
    }

    pub fn is_departed(&self, path: &Path) -> bool {
        self.live
            .as_ref()
            .and_then(|live| live.entries.iter().find(|entry| entry.file.path == path))
            .is_some_and(|entry| entry.departed)
    }

    fn wants_since_seen(&self, file: &ReviewFile) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.shown_state(&file.path).is_changed())
            && file.content.is_some()
            && !self.is_departed(&file.path)
    }

    fn prepare_since_seen(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.shown_file() else {
            return;
        };
        if !self.wants_since_seen(file) {
            return;
        }
        let key = (file.path.clone(), file.identity);
        let request = self
            .since_cache
            .lookup_or(&key, || (file.clone(), self.seen.clone()));
        let (file, store) = match request {
            SinceLookup::Cached(cached) => {
                self.notices.since_seen = None;
                self.since_display = cached;
                self.since_seen = self.since_display.is_some();
                self.since_unavailable = None;
                self.replace_shown_body(cx);
                return;
            }
            SinceLookup::Load(request) => request,
        };
        if self.since_loading.as_ref() == Some(&key) {
            return;
        }
        let Some(store) = store else { return };
        if store
            .record(&file.path)
            .and_then(|record| record.snapshot.as_ref())
            .is_none()
        {
            self.since_cache.insert(key, None);
            return;
        }
        self.spawn_since_seen_task(file, store, cx);
    }

    fn spawn_since_seen_task(
        &mut self,
        file: ReviewFile,
        store: SeenStore,
        cx: &mut Context<Self>,
    ) {
        let key = (file.path.clone(), file.identity);
        self.since_loading = Some(key.clone());
        let store_generation = self.generations.store_generation;
        let since_generation = self.since_generation;
        let mark_revision = self.mark_revision;
        let task = cx
            .background_executor()
            .spawn(async move { load_since_seen(file, store) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |view, cx| {
                if view.generations.store_generation != store_generation
                    || view.since_generation != since_generation
                    || view.since_loading.as_ref() != Some(&key)
                {
                    return;
                }
                view.since_loading = None;
                match result {
                    Ok(loaded) => {
                        let replacing_store = adopt_since_seen_store(
                            &mut view.seen,
                            loaded.store,
                            mark_revision,
                            view.mark_revision,
                        );
                        if replacing_store {
                            view.rebuild_seen_states();
                        }
                        view.notices.since_seen = loaded.warning;
                        view.since_unavailable = if loaded.cacheable {
                            None
                        } else {
                            Some(key.clone())
                        };
                        if loaded.cacheable {
                            view.since_cache.insert(key.clone(), loaded.file.clone());
                        }
                        view.since_display = loaded.file;
                        if view.since_display.is_some()
                            && view
                                .shown_file()
                                .is_some_and(|file| file.path == key.0 && file.identity == key.1)
                        {
                            view.since_seen = true;
                            view.replace_shown_body(cx);
                        }
                    }
                    Err(error) => view.notices.since_seen = Some(format!("Solo lo nuevo: {error}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn missing_seen_snapshot(&self, file: &ReviewFile) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| live.shown_state(&file.path).is_changed())
            && (self.since_unavailable.as_ref() == Some(&(file.path.clone(), file.identity))
                || self
                    .seen
                    .as_ref()
                    .and_then(|store| store.record(&file.path))
                    .and_then(|record| record.snapshot.as_ref())
                    .is_none())
    }

    pub fn can_toggle_since_seen(&self) -> bool {
        let Some(file) = self.shown_file() else {
            return false;
        };
        let changed = self
            .live
            .as_ref()
            .is_some_and(|live| live.shown_state(&file.path).is_changed());
        changed
            && (self
                .since_cache
                .get(&(file.path.clone(), file.identity))
                .is_some_and(Option::is_some)
                || self.since_display.is_some())
    }

    pub fn toggle_since_seen(&mut self, cx: &mut Context<Self>) {
        if self.since_loading.is_some() {
            return;
        }
        let Some(file) = self.shown_file() else {
            return;
        };
        let Some(live) = &self.live else { return };
        if !live.shown_state(&file.path).is_changed() || self.is_departed(&file.path) {
            return;
        }
        let key = (file.path.clone(), file.identity);
        if !self.since_cache.get(&key).is_some_and(Option::is_some) && self.since_display.is_none()
        {
            return;
        }
        self.since_seen = !self.since_seen;
        self.previous = false;
        self.expanded.clear();
        self.replace_shown_body(cx);
        cx.notify();
    }

    pub fn show_new(&mut self, cx: &mut Context<Self>) {
        let path = self.shown_file().map(|file| file.path.clone());
        let previous_pill = self.live.as_ref().and_then(|live| live.pill.clone());
        let destination = self
            .live
            .as_mut()
            .and_then(|live| live.show_new(path.as_deref()));
        self.update_pill(previous_pill, cx);
        if let Some(index) = destination {
            self.since_seen = false;
            self.since_display = None;
            self.since_generation += 1;
            self.since_loading = None;
            self.previous = false;
            if index == self.current_file {
                self.replace_shown_body(cx);
            } else {
                self.select(index, 0, cx);
            }
            self.prepare_since_seen(cx);
        }
        cx.notify();
    }

    pub fn mark_seen(&mut self, cx: &mut Context<Self>) {
        if self.mark_pending || self.since_loading.is_some() {
            return;
        }
        let Some(file) = self.shown_file().cloned() else {
            return;
        };
        if self.is_departed(&file.path) {
            return;
        }
        let Some(live) = &self.live else { return };
        let event = live.shown_state(&file.path).mark_event();
        let Some(store) = self.seen.clone() else {
            return;
        };
        self.spawn_mark_task(file, event, store, cx);
    }

    fn spawn_mark_task(
        &mut self,
        file: ReviewFile,
        event: MarkEvent,
        mut store: SeenStore,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else { return };
        let opened_state = live.shown_state(&file.path);
        let path = file.path.clone();
        let store_generation = self.generations.store_generation;
        let record_identity = file.identity;
        self.mark_pending = true;
        let task = cx.background_executor().spawn(async move {
            let warning = match event {
                MarkEvent::Mark => {
                    store.mark(&file.path, file.identity, file.content.as_deref())?
                }
                MarkEvent::Unmark => store.unmark(&file.path)?,
            };
            Ok(MarkResult {
                store,
                warning,
                opened_state,
            })
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |view, cx| {
                if view.generations.store_generation != store_generation {
                    return;
                }
                view.finish_mark(path, record_identity, event, result, cx);
            });
        })
        .detach();
    }

    fn rebuild_seen_states(&mut self) {
        if let (Some(live), Some(store)) = (&mut self.live, &self.seen) {
            live.rebuild_states(store);
        }
    }

    fn finish_mark(
        &mut self,
        path: PathBuf,
        identity: ContentIdentity,
        event: MarkEvent,
        result: std::io::Result<MarkResult>,
        cx: &mut Context<Self>,
    ) {
        self.mark_pending = false;
        match result {
            Ok(MarkResult {
                store,
                warning,
                opened_state,
            }) => {
                self.mark_revision += 1;
                self.notices.saved_mark(&store, warning);
                self.seen = Some(store);
                self.rebuild_seen_states();
                self.since_cache.invalidate(&path);
                let destination = self.live.as_mut().and_then(|live| {
                    match live.complete_mark(&path, &ReviewEvent::from(event), opened_state) {
                        Ok(destination) => destination,
                        Err(error) => {
                            self.notices.seen = Some(error.to_string());
                            None
                        }
                    }
                });
                if let (Some(live), Some(store)) = (&self.live, &self.seen) {
                    self.live = Some(live::merge(
                        live,
                        live.review.clone(),
                        store,
                        self.shown_file().map(|file| file.path.as_path()),
                    ));
                }
                let still_showing = self
                    .shown_file()
                    .is_some_and(|file| file.path == path && file.identity == identity);
                if still_showing && let Some((index, section)) = destination {
                    self.select(index, section, cx);
                }
            }
            Err(error) => self.notices.seen = Some(format!("Vistos: {error}")),
        }
        if let Some(pending) = self.pending_live.take() {
            self.apply_live(pending, cx);
        }
        cx.notify();
    }

    fn update_pill(&mut self, previous: Option<PillContent>, cx: &mut Context<Self>) {
        if ui::controls::reduce_motion() {
            self.pill_outgoing = None;
            self.pill_epoch += 1;
            return;
        }
        let present = self.live.as_ref().is_some_and(|live| live.pill.is_some());
        if previous.is_none() && present {
            self.pill_epoch += 1;
            self.pill_outgoing = None;
        } else if !present && let Some(previous) = previous {
            self.pill_outgoing = Some(previous);
            self.pill_epoch += 1;
            let epoch = self.pill_epoch;
            cx.spawn(async move |entity, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(PILL_EXIT_MS))
                    .await;
                let _ = entity.update(cx, |view, cx| {
                    if view.pill_epoch == epoch {
                        view.pill_outgoing = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn stop_live(&mut self) {
        self.live_task = None;
        self.pending_live = None;
        self.generations.invalidate_live();
        self.since_generation += 1;
        self.since_loading = None;
        self.home_generation.fetch_add(1, Ordering::Relaxed);
    }

    fn start_live(&mut self, cx: &mut Context<Self>) {
        let Some(live) = &self.live else { return };
        let mut latest = live.review.clone();
        let initial = latest.clone();
        let live_generation = self.generations.live_generation;
        let task = cx
            .background_executor()
            .spawn(async move { live_watchers(&initial) });
        self.live_task = Some(cx.spawn(async move |entity, cx| {
            let mut watcher = match task.await {
                Ok(watcher) => Arc::new(watcher),
                Err(OpenError::ComparisonGone(reason)) => {
                    let _ = entity.update(cx, |view, cx| {
                        if view.generations.live_generation == live_generation {
                            view.comparison_vanished(reason, cx);
                        }
                    });
                    return;
                }
                Err(error) => {
                    stop_live_notice(&entity, live_generation, error, cx);
                    return;
                }
            };
            let started = std::time::Instant::now();
            let mut retry = live::LiveRetry::default();
            let mut restart_watcher = false;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(workspace::watch::POLL_MS))
                    .await;
                let now = started.elapsed().as_millis() as u64;
                if retry.waiting(now) {
                    continue;
                }
                if restart_watcher {
                    let previous = latest.clone();
                    match cx
                        .background_executor()
                        .spawn(async move { live_watchers(&previous) })
                        .await
                    {
                        Ok(restarted) => watcher = Arc::new(restarted),
                        Err(OpenError::ComparisonGone(reason)) => {
                            let _ = entity.update(cx, |view, cx| {
                                if view.generations.live_generation == live_generation {
                                    view.comparison_vanished(reason, cx);
                                }
                            });
                            break;
                        }
                        Err(error) => {
                            stop_live_notice(&entity, live_generation, error, cx);
                            break;
                        }
                    }
                    restart_watcher = false;
                }
                let tick_watcher = watcher.clone();
                let force = retry.needs_reload();
                let changed = cx
                    .background_executor()
                    .spawn(async move { tick(&tick_watcher) })
                    .await;
                if matches!(changed, Ok(false)) && !force {
                    continue;
                }
                let request = entity.update(cx, |view, _| {
                    if view.generations.live_generation != live_generation
                        || view.pending_comparison.is_some()
                    {
                        return None;
                    }
                    Some(view.requests.begin(RequestKind::Reload))
                });
                let Ok(Some(request)) = request else {
                    break;
                };
                let previous = latest.clone();
                let result = match changed {
                    Ok(_) => {
                        cx.background_executor()
                            .spawn(async move { reload_once(&previous) })
                            .await
                    }
                    Err(error) => Err(error),
                };
                match result {
                    Ok(review) => {
                        retry.succeeded();
                        latest = Arc::new(review);
                        let latest = latest.clone();
                        let result = entity.update(cx, |view, cx| {
                            if view.generations.live_generation != live_generation
                                || !view.requests.is_latest(RequestKind::Reload, request)
                            {
                                return false;
                            }
                            view.notices.live = None;
                            view.apply_live(latest, cx);
                            true
                        });
                        if !matches!(result, Ok(true)) {
                            break;
                        }
                    }
                    Err(error) => {
                        if error.comparison_gone {
                            let _ = entity.update(cx, |view, cx| {
                                if view.generations.live_generation == live_generation
                                    && view.requests.is_latest(RequestKind::Reload, request)
                                {
                                    view.comparison_vanished(error.reason, cx);
                                }
                            });
                            break;
                        }
                        if error.worktree_changed {
                            let _ = entity.update(cx, |view, cx| {
                                if view.generations.live_generation == live_generation
                                    && view.requests.is_latest(RequestKind::Reload, request)
                                {
                                    view.pending_live = None;
                                    view.notices.live = Some(WORKTREE_CHANGED_LIVE_NOTICE.into());
                                    cx.notify();
                                }
                            });
                            break;
                        }
                        restart_watcher = error.restart_watcher;
                        retry.failed(started.elapsed().as_millis() as u64, error.reason);
                        let result = entity.update(cx, |view, cx| {
                            if view.generations.live_generation != live_generation
                                || !view.requests.is_latest(RequestKind::Reload, request)
                            {
                                return false;
                            }
                            view.notices.live = retry.notice.clone();
                            cx.notify();
                            true
                        });
                        if !matches!(result, Ok(true)) {
                            break;
                        }
                    }
                }
            }
        }));
    }

    fn apply_live(&mut self, next: Arc<ReviewSet>, cx: &mut Context<Self>) {
        if self.pending_comparison.is_some() {
            return;
        }
        if self
            .siblings_refreshed
            .is_none_or(|last| last.elapsed() >= compare::SIBLING_REFRESH_INTERVAL)
        {
            self.refresh_siblings(cx);
        }
        if let Some(live) = &self.live
            && let Err(error) =
                workspace::ensure_same_worktree(&live.review.worktree, &next.worktree)
        {
            self.live_task = None;
            self.pending_live = None;
            self.notices.live = Some(match error {
                OpenError::WorktreeChanged => WORKTREE_CHANGED_LIVE_NOTICE.into(),
                error => format!("En vivo no disponible: {error}. Pulsa ⌘R para reintentar"),
            });
            cx.notify();
            return;
        }
        if self.mark_pending {
            self.pending_live = Some(next);
            return;
        }
        let open = self.shown_file().cloned();
        let Some(live) = &self.live else { return };
        let Some(seen) = &self.seen else { return };
        let previous_pill = live.pill.clone();
        let merged = live::merge(
            live,
            next,
            seen,
            open.as_ref().map(|file| file.path.as_path()),
        );
        if let Some(file) = &open {
            self.current_file = merged.index_of(&file.path).unwrap_or(self.current_file);
        }
        self.notices.review = merged.review.notice.clone();
        self.screen = Screen::Review(merged.review.clone());
        self.live = Some(merged);
        self.update_pill(previous_pill, cx);
        self.rebuild_tree();
        self.request_notes_sync(cx);
        if open.is_none() {
            self.replace_shown_body(cx);
        }
        cx.notify();
    }

    fn reload(&mut self, _: &Reload, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Inicio { .. }) {
            self.load_home(cx);
            return;
        }
        if let Some((path, comparison, target)) = reload_request(&self.screen, root_handle(window))
        {
            defer_start_loading(path, comparison, target, cx);
        }
    }
}

impl Render for AstreoView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let latest = match &self.screen {
            Screen::Review(review) => Some(review.clone()),
            _ => None,
        };
        let title = ui::title_bar::render(self, latest.as_deref(), window, cx);
        let content = match &self.screen {
            Screen::Inicio { .. } => ui::inicio::render(self).into_any_element(),
            Screen::Loading(path) => ui::empty_states::loading(path).into_any_element(),
            Screen::Error { error, .. } => ui::empty_states::error(self, error).into_any_element(),
            Screen::Review(review)
                if !self.notes_page_open()
                    && self
                        .live
                        .as_ref()
                        .is_none_or(|live| live.entries.is_empty())
                    && review.files.is_empty() =>
            {
                if matches!(self.comparison, CompareTarget::Uncommitted) {
                    ui::empty_states::clean(self, review, cx).into_any_element()
                } else {
                    ui::empty_states::compared_clean(self, review, cx).into_any_element()
                }
            }
            Screen::Review(_) => ui::controls::row()
                .items_start()
                .gap_0()
                .size_full()
                .min_h_0()
                .child(ui::sidebar::render(self, cx))
                .child(if self.notes_page_open() {
                    ui::notes_page::render(self, cx)
                } else {
                    ui::code_panel::render(self, window, cx)
                })
                .into_any_element(),
        };
        div()
            .id("astreo-root")
            .relative()
            .key_context("Astreo")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .font_family(FONT_UI)
            .text_size(px(BODY_SIZE))
            .text_color(INK)
            .bg(WINDOW)
            .border(px(HAIRLINE_WIDTH))
            .border_color(WINDOW_EDGE)
            .rounded(px(RADIUS_WINDOW))
            .overflow_hidden()
            .on_action(cx.listener(|_, _: &OpenFolder, window, cx| prompt_folder(window, cx)))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(|view, _: &ToggleCompareMenu, window, cx| {
                view.toggle_compare_menu(window, cx)
            }))
            .on_action(cx.listener(|view, _: &ToggleWorktreeMenu, window, cx| {
                view.toggle_worktree_menu(window, cx)
            }))
            .on_action(cx.listener(|view, _: &CompareUncommitted, window, cx| {
                view.close_menu(window, cx);
                view.return_uncommitted(cx);
            }))
            .on_action(cx.listener(|view, _: &MenuUp, _, cx| view.move_menu_highlight(false, cx)))
            .on_action(cx.listener(|view, _: &MenuDown, _, cx| view.move_menu_highlight(true, cx)))
            .on_action(
                cx.listener(|view, _: &MenuConfirm, window, cx| view.confirm_menu(window, cx)),
            )
            .on_action(cx.listener(|view, _: &MenuClose, window, cx| view.close_menu(window, cx)))
            .on_action(cx.listener(|view, _: &MarkSeen, _, cx| view.mark_seen(cx)))
            .on_action(cx.listener(|view, _: &ToggleSinceSeen, _, cx| view.toggle_since_seen(cx)))
            .on_action(cx.listener(|view, _: &ShowNew, _, cx| view.show_new(cx)))
            .on_action(cx.listener(|view, _: &NextSection, _, cx| view.navigate(true, cx)))
            .on_action(cx.listener(|view, _: &PreviousSection, _, cx| view.navigate(false, cx)))
            .on_action(cx.listener(|view, _: &ScrollUp, _, cx| view.scroll(false, cx)))
            .on_action(cx.listener(|view, _: &ScrollDown, _, cx| view.scroll(true, cx)))
            .on_action(cx.listener(|view, _: &CloseWindow, window, cx| {
                if view.close_after_notes(window, cx) {
                    window.remove_window();
                }
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(Self::open_hero))
            .on_action(cx.listener(|view, _: &NewNote, window, cx| view.new_note(window, cx)))
            .on_action(
                cx.listener(|view, _: &NextNote, window, cx| view.navigate_note(true, window, cx)),
            )
            .on_action(cx.listener(|view, _: &PreviousNote, window, cx| {
                view.navigate_note(false, window, cx)
            }))
            .on_action(cx.listener(|view, _: &SaveNote, window, cx| view.save_note(window, cx)))
            .on_action(cx.listener(|view, _: &CancelNote, window, cx| view.cancel_note(window, cx)))
            .on_action(cx.listener(|view, _: &NewLine, window, cx| {
                if let Some(composer) = view
                    .notes
                    .as_ref()
                    .and_then(|notes| notes.composer.as_ref())
                {
                    composer
                        .editor
                        .update(cx, |editor, cx| editor.newline(window, cx));
                }
            }))
            .on_action(
                cx.listener(|view, _: &ToggleNotes, window, cx| view.toggle_notes(window, cx)),
            )
            .on_action(cx.listener(|view, _: &NotesUp, _, cx| view.move_page_selection(false, cx)))
            .on_action(cx.listener(|view, _: &NotesDown, _, cx| view.move_page_selection(true, cx)))
            .on_action(
                cx.listener(|view, _: &OpenNote, window, cx| view.open_page_selection(window, cx)),
            )
            .on_action(cx.listener(|view, _: &CloseNotes, window, cx| {
                if let Some(notes) = &mut view.notes
                    && notes.menu.take().is_some()
                {
                    cx.notify();
                    return;
                }
                view.toggle_notes(window, cx);
            }))
            .on_action(cx.listener(|view, _: &CopyPrompt, _, cx| view.copy_prompt(cx)))
            .on_modifiers_changed(
                cx.listener(|view, event: &ModifiersChangedEvent, window, cx| {
                    if view.composer_focused(window, cx) || view.notes_page_open() {
                        return;
                    }
                    view.set_previous(event.modifiers.alt, cx)
                }),
            )
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                let mut target = view.open_target(window);
                for path in paths.paths() {
                    let path = path.clone();
                    cx.defer(move |app| open_path(path, target, app));
                    target = OpenTarget::NewWindow;
                }
            }))
            .child(ui::note_card::menu(self, cx))
            .child(title)
            .child(div().flex_1().min_h_0().child(content))
            .child(
                div().absolute().bottom_0().left_0().right_0().children(
                    self.display_notice()
                        .iter()
                        .chain(self.font_notice.iter())
                        .cloned()
                        .reduce(|joined, message| format!("{joined} · {message}"))
                        .map(notice_banner),
                ),
            )
    }
}

fn body_rows(
    file: Option<&ReviewFile>,
    previous: bool,
    expanded: &HashSet<usize>,
    notes: &NoteRows,
) -> Vec<Row> {
    let text = file.and_then(ReviewFile::text);
    if previous {
        return text.map_or_else(Vec::new, |text| {
            (0..text.old_lines.len()).map(Row::OldLine).collect()
        });
    }
    let mut rows = Vec::new();
    notes.append_at(None, &mut rows);
    let Some(text) = text else {
        return rows;
    };
    for row in &text.rows {
        match row {
            Row::Fold { range }
                if expanded.contains(&range.start)
                    || range.clone().any(|index| notes.has_line(index)) =>
            {
                for index in range.clone() {
                    rows.push(Row::Line(index));
                    notes.append_at(Some(index), &mut rows);
                }
            }
            Row::Line(index) => {
                rows.push(row.clone());
                notes.append_at(Some(*index), &mut rows);
            }
            _ => rows.push(row.clone()),
        }
    }
    rows
}

fn row_line_number(file: &ReviewFile, row: &Row) -> Option<usize> {
    let text = file.text()?;
    match row {
        Row::Line(index) | Row::GhostFragment(index) => {
            text.lines.get(*index).map(|line| line.number)
        }
        Row::OldLine(index) => text.old_lines.get(*index).map(|line| line.number),
        Row::Fold { range } => text.lines.get(range.start).map(|line| line.number),
        Row::SectionHeader(index) => text
            .sections
            .get(*index)
            .and_then(|section| text.lines.get(section.range.start))
            .map(|line| line.number),
        _ => None,
    }
}

fn replaced_body_rows(
    previous_file: Option<&ReviewFile>,
    previous_rows: &[Row],
    next_file: Option<&ReviewFile>,
    previous: bool,
    expanded: &HashSet<usize>,
    scroll: ListOffset,
    notes: &NoteRows,
) -> (Vec<Row>, ListOffset) {
    let anchor = previous_file.and_then(|file| {
        previous_rows
            .iter()
            .skip(scroll.item_ix)
            .find_map(|row| row_line_number(file, row))
    });
    let rows = body_rows(next_file, previous, expanded, notes);
    let target = match (anchor, next_file) {
        (Some(anchor), Some(file)) => rows
            .iter()
            .position(|row| row_line_number(file, row).is_some_and(|number| number >= anchor)),
        _ => None,
    };
    let item_ix = match (anchor, target) {
        (_, Some(target)) => target,
        (Some(_), None) => rows.len().saturating_sub(1),
        (None, None) => scroll.item_ix.min(rows.len().saturating_sub(1)),
    };
    (
        rows,
        ListOffset {
            item_ix,
            offset_in_item: scroll.offset_in_item,
        },
    )
}

struct MarkResult {
    store: SeenStore,
    warning: Option<String>,
    opened_state: ReviewState,
}

const SINCE_CACHE_FILES: usize = 64;
type SinceKey = (PathBuf, ContentIdentity);

#[derive(Default)]
struct SinceCache {
    entries: VecDeque<(SinceKey, Option<ReviewFile>)>,
}

enum SinceLookup<T> {
    Cached(Option<ReviewFile>),
    Load(T),
}

impl SinceCache {
    fn lookup_or<T>(&self, key: &SinceKey, load: impl FnOnce() -> T) -> SinceLookup<T> {
        match self.get(key) {
            Some(cached) => SinceLookup::Cached(cached.clone()),
            None => SinceLookup::Load(load()),
        }
    }

    fn get(&self, key: &SinceKey) -> Option<&Option<ReviewFile>> {
        self.entries
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, file)| file)
    }

    fn insert(&mut self, key: SinceKey, file: Option<ReviewFile>) {
        self.entries.retain(|(candidate, _)| candidate != &key);
        self.entries.push_back((key, file));
        while self.entries.len() > SINCE_CACHE_FILES {
            self.entries.pop_front();
        }
    }

    fn invalidate(&mut self, path: &Path) {
        self.entries.retain(|((candidate, _), _)| candidate != path);
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

struct SinceLoaded {
    cacheable: bool,
    file: Option<ReviewFile>,
    store: Option<SeenStore>,
    warning: Option<String>,
}

fn load_since_seen(mut file: ReviewFile, mut store: SeenStore) -> std::io::Result<SinceLoaded> {
    let snapshot = match store.snapshot(&file.path) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            if !crate::seen::should_discard_snapshot(&error) {
                return Ok(SinceLoaded {
                    cacheable: false,
                    file: None,
                    store: None,
                    warning: Some(format!("Solo lo nuevo: {error}")),
                });
            }
            let cleanup = store.discard_snapshot(&file.path);
            let warning = match cleanup {
                Ok(Some(warning)) => format!("Solo lo nuevo: {error} · {warning}"),
                Ok(None) => format!("Solo lo nuevo: {error}"),
                Err(cleanup_error) => format!("Solo lo nuevo: {error} · {cleanup_error}"),
            };
            return Ok(SinceLoaded {
                cacheable: true,
                file: None,
                store: Some(store),
                warning: Some(warning),
            });
        }
    };
    let Some(snapshot) = snapshot else {
        return Ok(SinceLoaded {
            cacheable: true,
            file: None,
            store: None,
            warning: None,
        });
    };
    let body = build_since_seen(&file, snapshot)?;
    let file = if body.sections.is_empty() {
        None
    } else {
        file.body = FileBody::Text(Arc::new(body));
        Some(file)
    };
    Ok(SinceLoaded {
        cacheable: true,
        file,
        store: None,
        warning: None,
    })
}

const WORKTREE_CHANGED_LIVE_NOTICE: &str = "En vivo: el worktree cambió; pulsa ⌘R";

struct LiveReloadError {
    reason: String,
    worktree_changed: bool,
    restart_watcher: bool,
    comparison_gone: bool,
}

struct LiveWatchers {
    current: workspace::watch::WatchHandle,
    other: Option<(PathBuf, workspace::watch::WatchHandle)>,
}

fn live_watchers(review: &ReviewSet) -> std::result::Result<LiveWatchers, OpenError> {
    let current = workspace::watch::watch(&review.worktree)?;
    let other = if let CompareTarget::Worktree { path } = &review.comparison.target {
        let watcher = workspace::watch::watch(path).map_err(|error| {
            if matches!(path.try_exists(), Ok(false)) {
                workspace::worktree_gone(path)
            } else {
                OpenError::from(error)
            }
        })?;
        Some((path.clone(), watcher))
    } else {
        None
    };
    Ok(LiveWatchers { current, other })
}

fn tick(watchers: &LiveWatchers) -> std::result::Result<bool, LiveReloadError> {
    let tick_watcher = |watcher: &workspace::watch::WatchHandle| {
        watcher.tick().map_err(|error| LiveReloadError {
            reason: error.to_string(),
            worktree_changed: false,
            restart_watcher: true,
            comparison_gone: false,
        })
    };
    let current_changed = tick_watcher(&watchers.current)?;
    let other_changed = if let Some((path, watcher)) = &watchers.other {
        let exists = path.try_exists().map_err(|error| LiveReloadError {
            reason: error.to_string(),
            worktree_changed: false,
            restart_watcher: true,
            comparison_gone: false,
        })?;
        if !exists {
            return Err(LiveReloadError {
                reason: workspace::worktree_gone(path).to_string(),
                worktree_changed: false,
                restart_watcher: false,
                comparison_gone: true,
            });
        }
        tick_watcher(watcher)?
    } else {
        false
    };
    Ok(current_changed || other_changed)
}

fn reload_once(previous: &ReviewSet) -> std::result::Result<ReviewSet, LiveReloadError> {
    let reloaded = workspace::reload(&previous.worktree, previous);
    reloaded.map_err(|error| LiveReloadError {
        worktree_changed: matches!(error, OpenError::WorktreeChanged),
        reason: match &error {
            OpenError::ComparisonGone(reason) => reason.clone(),
            _ => error.to_string(),
        },
        restart_watcher: false,
        comparison_gone: matches!(error, OpenError::ComparisonGone(_)),
    })
}

fn stop_live_notice(
    entity: &WeakEntity<AstreoView>,
    live_generation: usize,
    error: impl std::fmt::Display,
    cx: &mut AsyncApp,
) {
    let _ = entity.update(cx, |view, cx| {
        if view.generations.live_generation == live_generation {
            view.notices.live = Some(format!(
                "En vivo no disponible: {error}. Pulsa ⌘R para reintentar"
            ));
            cx.notify();
        }
    });
}

fn notice_banner(message: String) -> Div {
    div()
        .px(px(SPACE_XL))
        .py(px(SPACE_XS))
        .text_color(MUTED)
        .text_size(px(CAPTION_SIZE))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(message)
}

pub fn new_window(app: &mut App) -> Result<WindowHandle<AstreoView>> {
    let window = app.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
                app,
            ))),
            window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
            window_background: WindowBackgroundAppearance::Blurred,
            titlebar: Some(TitlebarOptions {
                title: Some(app.global::<AppState>().app_name.into()),
                appears_transparent: true,
                traffic_light_position: Some(point(
                    px(TRAFFIC_LIGHT_INSET),
                    px(TRAFFIC_LIGHT_INSET),
                )),
            }),
            ..Default::default()
        },
        |window, app| app.new(|cx| AstreoView::new(window, cx)),
    )?;
    app.global_mut::<AppState>().windows.push(window);
    Ok(window)
}

pub fn show_inicio(app: &mut App) {
    match new_window(app) {
        Ok(window) => {
            let _ = window.update(app, |view, _, cx| view.load_home(cx));
        }
        Err(error) => window_open_failed(error, app),
    }
}

pub fn prompt_folder(window: &mut Window, app: &mut App) {
    let origin = window.window_handle().downcast::<AstreoView>();
    let selection = app.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: true,
        prompt: Some("Abrir carpeta".into()),
    });
    app.spawn(async move |cx| match selection.await {
        Ok(Ok(Some(paths))) => {
            let _ = cx.update(|app| {
                for path in paths {
                    let target = origin
                        .filter(|window| {
                            window.read(app).is_ok_and(|view| {
                                matches!(view.screen, Screen::Inicio { .. } | Screen::Error { .. })
                            })
                        })
                        .map(OpenTarget::Reuse)
                        .unwrap_or_else(|| inicio_target(app));
                    open_path(path, target, app);
                }
            });
        }
        Ok(Err(error)) => {
            let _ = cx.update(|app| set_notice(origin, error.to_string(), app));
        }
        Ok(Ok(None)) => (),
        Err(error) => {
            let message = format!("No se pudo completar la selección de carpeta: {error}");
            let _ = cx.update(|app| set_notice(origin, message, app));
        }
    })
    .detach();
}

pub fn root_handle(window: &Window) -> Option<WindowHandle<AstreoView>> {
    window.window_handle().downcast::<AstreoView>()
}

pub fn set_notice(origin: Option<WindowHandle<AstreoView>>, message: String, app: &mut App) {
    prune_windows(app);
    let frontmost = app
        .active_window()
        .and_then(|window| window.downcast::<AstreoView>());
    let live = app.windows();
    let target = origin
        .filter(|window| {
            live.iter()
                .any(|handle| handle.window_id() == window.window_id())
        })
        .or(frontmost)
        .or_else(|| app.global::<AppState>().windows.last().copied());
    if let Some(window) = target {
        let _ = window.update(app, |view, _, cx| {
            view.notices.review = Some(message);
            cx.notify();
        });
    } else {
        eprintln!("{message}");
    }
}

pub fn prune_windows(app: &mut App) {
    let registered: Vec<_> = app
        .global::<AppState>()
        .windows
        .iter()
        .map(|window| window.window_id())
        .collect();
    let live: Vec<_> = app
        .windows()
        .iter()
        .map(|window| window.window_id())
        .collect();
    let retained = live_handles(&registered, &live);
    app.global_mut::<AppState>()
        .windows
        .retain(|window| retained.contains(&window.window_id()));
}

fn live_handles(registered: &[WindowId], live: &[WindowId]) -> Vec<WindowId> {
    registered
        .iter()
        .copied()
        .filter(|window| live.contains(window))
        .collect()
}

pub fn inicio_target(app: &App) -> OpenTarget {
    app.global::<AppState>()
        .windows
        .iter()
        .copied()
        .find(|window| {
            window
                .read(app)
                .is_ok_and(|view| matches!(view.screen, Screen::Inicio { .. }))
        })
        .map(OpenTarget::Reuse)
        .unwrap_or(OpenTarget::NewWindow)
}

pub fn window_open_failed(error: impl std::fmt::Display, app: &mut App) {
    eprintln!("No se pudo abrir Astreo: {error}");
    if app.windows().is_empty() {
        std::process::exit(1);
    } else {
        set_notice(None, format!("No se pudo abrir otra ventana: {error}"), app);
    }
}

fn code_advance(window: &Window) -> (Pixels, Option<String>) {
    let text_system = window.text_system();
    let font = text_system.resolve_font(&ui::controls::code_font());
    match text_system.advance(font, px(CODE_SIZE), 'm') {
        Ok(advance) => (advance.width, None),
        Err(error) => {
            eprintln!("No se pudo medir la fuente del código: {error}");
            (
                px(CODE_SIZE) * 0.6,
                Some("No se pudo medir la fuente de código".into()),
            )
        }
    }
}

pub fn open_path(path: PathBuf, target: OpenTarget, app: &mut App) {
    if let Err(error) = try_open_path(path, target, app) {
        window_open_failed(error, app);
    }
}

pub fn try_open_path(path: PathBuf, target: OpenTarget, app: &mut App) -> Result<()> {
    prune_windows(app);
    let target = match target {
        OpenTarget::Reuse(window) => window,
        OpenTarget::NewWindow => new_window(app)?,
    };
    defer_start_loading(path, LoadPurpose::Open, target, app);
    Ok(())
}

fn window_showing_worktree(
    app: &App,
    worktree: &Path,
    except: WindowHandle<AstreoView>,
) -> Option<WindowHandle<AstreoView>> {
    app.global::<AppState>()
        .windows
        .iter()
        .copied()
        .find(|window| {
            *window != except
                && window.read(app).is_ok_and(|view| {
                    view.review()
                        .is_some_and(|review| review.worktree == worktree)
                })
        })
}

fn show_review(
    review: ReviewSet,
    seen: SeenStore,
    notes: NoteStore,
    outcome: InstallOutcome,
    notice: Option<String>,
    target: WindowHandle<AstreoView>,
    app: &mut App,
) {
    if let Some(existing) = window_showing_worktree(app, &review.worktree, target) {
        save_recent(review.worktree, existing, app);
        let _ = existing.update(app, |_, window, _| window.activate_window());
        let _ = target.update(app, |_, window, _| window.remove_window());
        prune_windows(app);
        return;
    }
    let recent_path = review.worktree.clone();
    let installed = target.update(app, |view, window, cx| {
        if !view.install_loaded_comparison(outcome, review.comparison.target.clone(), notice) {
            return Err(view
                .notices
                .comparison
                .clone()
                .unwrap_or_else(|| "No se pudo instalar la comparación".into()));
        }
        let review = Arc::new(review);
        view.live = Some(LiveState::new(review.clone(), &seen));
        view.notices.seen = seen.notice.clone();
        view.notices.review = review.notice.clone();
        view.seen = Some(seen);
        view.notices.notes = None;
        view.notices.notes_action = None;
        view.notes = Some(NotesState::new(notes));
        view.screen = Screen::Review(review);
        view.since_seen = false;
        view.since_unavailable = None;
        view.since_display = None;
        view.pill_outgoing = None;
        view.pill_epoch += 1;
        view.since_cache.clear();
        view.since_loading = None;
        view.since_generation += 1;
        view.mark_pending = false;
        view.pending_live = None;
        view.current_file = 0;
        view.current_section = 0;
        view.horizontal_offset = px(0.);
        view.expanded.clear();
        view.rebuild_tree();
        view.rebuild_rows();
        window.set_window_title(&format!("{} — Astreo", recent_path.display()));
        window.activate_window();
        window.focus(&view.focus);
        view.load_home(cx);
        view.notices.live = None;
        view.prepare_since_seen(cx);
        view.start_live(cx);
        view.refresh_siblings(cx);
        view.request_notes_sync(cx);
        cx.notify();
        Ok(())
    });
    if let Ok(Err(message)) = installed {
        show_error(recent_path, OpenError::Failed(message), target, app);
        return;
    }
    save_recent(recent_path, target, app);
}

fn show_error(path: PathBuf, error: OpenError, target: WindowHandle<AstreoView>, app: &mut App) {
    let _ = target.update(app, |view, _, cx| {
        view.screen = Screen::Error { path, error };
        view.pending_comparison = None;
        view.load_home(cx);
        cx.notify();
    });
}

fn reload_request(
    screen: &Screen,
    current_window: Option<WindowHandle<AstreoView>>,
) -> Option<(PathBuf, LoadPurpose, WindowHandle<AstreoView>)> {
    let target = current_window?;
    let (path, comparison) = match screen {
        Screen::Review(review) => (
            review.worktree.clone(),
            LoadPurpose::Reload(review.comparison.target.clone()),
        ),
        Screen::Error { path, .. } => (path.clone(), LoadPurpose::Open),
        Screen::Loading(_) | Screen::Inicio { .. } => return None,
    };
    Some((path, comparison, target))
}

fn defer_start_loading(
    path: PathBuf,
    purpose: LoadPurpose,
    target: WindowHandle<AstreoView>,
    cx: &mut App,
) {
    cx.defer(move |app| start_loading(path, purpose, target, app));
}

fn start_loading(
    path: PathBuf,
    purpose: LoadPurpose,
    target: WindowHandle<AstreoView>,
    app: &mut App,
) {
    if target.read(app).is_ok_and(AstreoView::notes_worker_busy) {
        app.spawn(async move |cx| {
            notes::wait_for_notes_idle(target, cx).await;
            let _ = cx.update(|app| start_loading(path, purpose, target, app));
        })
        .detach();
        return;
    }

    let Ok((store_generation, request, captured_notes)) = target.update(app, |view, window, cx| {
        view.close_menu(window, cx);
        let captured_notes = view.capture_pending_notes();
        view.invalidate_comparison_requests();
        view.pending_comparison = Some(load_target_for(&purpose));
        view.open_menu = None;
        view.generations.replace_stores();
        view.live_task = None;
        view.pending_live = None;
        view.live = None;
        view.seen = None;
        view.notes = None;
        view.notices.notes = None;
        view.notices.notes_action = None;
        view.notices.review = None;
        view.since_seen = false;
        view.since_loading = None;
        view.mark_pending = false;
        view.since_generation += 1;
        view.home_generation.fetch_add(1, Ordering::Relaxed);
        view.screen = Screen::Loading(path.clone());
        view.previous = false;
        cx.notify();
        let request = view.requests.begin(RequestKind::Comparison);
        (view.generations.store_generation, request, captured_notes)
    }) else {
        match new_window(app) {
            Ok(window) => start_loading(path, purpose, window, app),
            Err(error) => window_open_failed(error, app),
        }
        return;
    };
    let app_name = app.global::<AppState>().app_name;
    let loading_path = path.clone();
    let task = app.background_executor().spawn(async move {
        let loaded = match workspace::load_target(&loading_path, &load_target_for(&purpose)) {
            Ok(review) => Ok((review, None)),
            Err(OpenError::ComparisonGone(reason)) if matches!(purpose, LoadPurpose::Reload(_)) => {
                workspace::load(&loading_path)
                    .map(|review| (review, Some(reason.clone())))
                    .map_err(|error| (error, Some(reason)))
            }
            Err(error) => Err((error, None)),
        };
        let (review, notice) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                if let Some(captured) = captured_notes {
                    notes::persist_captured_notes(captured, None).report();
                }
                return Err(error);
            }
        };
        let seen = SeenStore::load(app_name, &review.worktree)
            .unwrap_or_else(|error| SeenStore::memory(&review.worktree, error));
        let mut notes = NoteStore::load(app_name, &review.worktree)
            .unwrap_or_else(|error| NoteStore::memory(&review.worktree, error));
        let notes_outcome = captured_notes
            .map(|captured| notes::persist_captured_notes(captured, Some((&review, &mut notes))))
            .and_then(notes::CapturedResult::report);
        Ok::<_, (OpenError, Option<String>)>((
            review,
            seen,
            notes,
            notes_outcome,
            install_outcome(&purpose, notice.is_some()),
            notice,
        ))
    });
    app.spawn(async move |cx| {
        let result = task.await;
        let _ = cx.update(|app| {
            if !target.read(app).is_ok_and(|view| {
                view.generations.store_generation == store_generation
                    && view.requests.is_latest(RequestKind::Comparison, request)
            }) {
                return;
            }
            match result {
                Ok((review, seen, notes, outcome, install, notice)) => {
                    show_review(review, seen, notes, install, notice, target, app);
                    if let Some(outcome) = outcome {
                        let _ =
                            target.update(app, |view, _, _| view.notices.complete_notes(outcome));
                    }
                }
                Err((error, vanished)) => {
                    if let Some(reason) = vanished {
                        let _ = target.update(app, |view, _, _| {
                            view.set_failed_reload_notice(&reason, &error.to_string());
                        });
                    }
                    show_error(path, error, target, app);
                }
            }
        });
    })
    .detach();
}

fn save_recent(path: PathBuf, target: WindowHandle<AstreoView>, app: &mut App) {
    let app_name = app.global::<AppState>().app_name;
    let lock = app.global::<AppState>().recent_lock.clone();
    let task = app.background_executor().spawn(async move {
        let _guard = lock.lock().map_err(|_| {
            std::io::Error::other(format!(
                "{app_name}/recents.json: No se pudieron guardar los recientes"
            ))
        })?;
        let mut recents = Recents::load(app_name)?;
        let notice = recents.notice.take();
        recents.record(&path)?;
        Ok::<_, std::io::Error>(notice)
    });
    app.spawn(async move |cx| match task.await {
        Ok(notice) => {
            let _ = cx.update(|app| {
                let _ = target.update(app, |view, _, cx| view.load_home(cx));
                if let Some(notice) = notice {
                    set_notice(Some(target), notice, app);
                }
            });
        }
        Err(error) => {
            let _ = cx.update(|app| set_notice(Some(target), format!("Recientes: {error}"), app));
        }
    })
    .detach();
}

struct HomeResults {
    summaries: Vec<Arc<WorktreeSummary>>,
    unavailable: Vec<(PathBuf, String)>,
}

fn unavailable_reason(error: &OpenError) -> String {
    match error {
        OpenError::Missing(_) => "ya no existe".into(),
        _ => error.to_string(),
    }
}

fn load_summaries(
    paths: Vec<PathBuf>,
    home_generation: Arc<AtomicUsize>,
    expected: usize,
    executor: &BackgroundExecutor,
) -> Task<HomeResults> {
    executor.spawn(async move {
        let mut results = HomeResults {
            summaries: Vec::new(),
            unavailable: Vec::new(),
        };
        let mut visited = HashSet::new();
        for path in paths {
            if home_generation.load(Ordering::Relaxed) != expected {
                break;
            }
            if !visited.insert(path.clone()) {
                continue;
            }
            match workspace::summary(&path) {
                Ok(summary) => {
                    visited.insert(summary.worktree.clone());
                    let siblings = workspace::worktrees::list(&summary.worktree);
                    results.summaries.push(Arc::new(summary));
                    match siblings {
                        Ok(siblings) => {
                            for sibling in siblings {
                                if home_generation.load(Ordering::Relaxed) != expected {
                                    return results;
                                }
                                if !visited.insert(sibling.path.clone()) {
                                    continue;
                                }
                                match workspace::summary(&sibling.path) {
                                    Ok(summary) => results.summaries.push(Arc::new(summary)),
                                    Err(error) => {
                                        eprintln!("{}: {error}", sibling.path.display());
                                        results
                                            .unavailable
                                            .push((sibling.path, unavailable_reason(&error)));
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            eprintln!("{}: {error}", path.display());
                            results
                                .unavailable
                                .push((path, format!("Worktrees: {error}")));
                        }
                    }
                }
                Err(error) => {
                    eprintln!("{}: {error}", path.display());
                    results.unavailable.push((path, unavailable_reason(&error)));
                }
            }
        }
        results
    })
}

fn merge_home(view: &mut AstreoView, results: HomeResults, cx: &mut Context<AstreoView>) {
    view.home = results.summaries;
    if view.notices.review.is_none() {
        view.notices.review = view.home.iter().find_map(|summary| summary.notice.clone());
    }
    view.unavailable_recents = results.unavailable;
    if let Screen::Inicio { loaded } = &mut view.screen {
        *loaded = true;
    }
    cx.notify();
}

fn load_home(
    entity: Entity<AstreoView>,
    home_generation: Arc<AtomicUsize>,
    expected: usize,
    current_path: Option<PathBuf>,
    app: &mut App,
) {
    let app_name = app.global::<AppState>().app_name;
    let lock = app.global::<AppState>().recent_lock.clone();
    let task = app.background_executor().spawn(async move {
        let mut warnings = Vec::new();
        for (source, result) in [
            ("Vistos", SeenStore::prune_missing_worktrees(app_name)),
            ("Notas", NoteStore::prune_missing_worktrees(app_name)),
        ] {
            match result {
                Ok((_, notices)) => warnings.extend(notices),
                Err(error) => warnings.push(format!("{source}: {error}")),
            }
        }
        let pruning_notice = if warnings.is_empty() {
            None
        } else {
            Some(warnings.join(" · "))
        };
        let recents = match lock.lock() {
            Ok(_guard) => Recents::load(app_name),
            Err(error) => Err(std::io::Error::other(format!("Recientes: {error}"))),
        };
        (recents, ui::inicio::local_hour(), pruning_notice)
    });
    app.spawn(async move |cx| {
        let (recents, hour, pruning_notice) = task.await;
        let _ = entity.update(cx, |view, cx| {
            view.notices.prune = pruning_notice;
            cx.notify();
        });
        if home_generation.load(Ordering::Relaxed) != expected {
            return;
        }
        let recents = match recents {
            Ok(recents) => recents,
            Err(error) => {
                let _ = entity.update(cx, |view, cx| {
                    view.notices.review = Some(error.to_string());
                    if let Screen::Inicio { loaded } = &mut view.screen {
                        *loaded = true;
                    }
                    cx.notify();
                });
                return;
            }
        };
        let mut paths = recents
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>();
        if let Some(current) = current_path
            && !paths.contains(&current)
        {
            paths.push(current);
        }
        let _ = entity.update(cx, |view, cx| {
            view.recents = recents.entries;
            view.hour = hour;
            if recents.notice.is_some() {
                view.notices.review = recents.notice;
            }
            cx.notify();
        });
        let results = load_summaries(
            paths,
            home_generation.clone(),
            expected,
            cx.background_executor(),
        )
        .await;
        if home_generation.load(Ordering::Relaxed) != expected {
            return;
        }
        let _ = entity.update(cx, |view, cx| merge_home(view, results, cx));
    })
    .detach();
}

pub const CODE_VIEW_CONTEXT: &str = "Astreo && !NoteEditor && !NotesPage && !Menu";

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-o", OpenFolder, Some("Astreo")),
        KeyBinding::new("cmd-r", Reload, Some("Astreo")),
        KeyBinding::new("cmd-k", ToggleCompareMenu, Some("Astreo")),
        KeyBinding::new("cmd-shift-o", ToggleWorktreeMenu, Some("Astreo")),
        KeyBinding::new("cmd-0", CompareUncommitted, Some("Astreo")),
        KeyBinding::new("up", MenuUp, Some("Menu")),
        KeyBinding::new("down", MenuDown, Some("Menu")),
        KeyBinding::new("enter", MenuConfirm, Some("Menu")),
        KeyBinding::new("escape", MenuClose, Some("Menu")),
        KeyBinding::new("v", MarkSeen, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("t", ToggleSinceSeen, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("cmd-j", ShowNew, Some("Astreo")),
        KeyBinding::new("space", NextSection, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("shift-space", PreviousSection, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("up", ScrollUp, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("down", ScrollDown, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("cmd-w", CloseWindow, Some("Astreo")),
        KeyBinding::new("cmd-q", Quit, Some("Astreo")),
        KeyBinding::new("enter", OpenHero, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("escape", CancelNote, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("n", NewNote, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("j", NextNote, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("k", PreviousNote, Some(CODE_VIEW_CONTEXT)),
        KeyBinding::new("up", NotesUp, Some("NotesPage")),
        KeyBinding::new("down", NotesDown, Some("NotesPage")),
        KeyBinding::new("enter", OpenNote, Some("NotesPage")),
        KeyBinding::new("escape", CloseNotes, Some("NotesPage")),
        KeyBinding::new("cmd-c", CopyPrompt, Some("NotesPage")),
    ]
}

pub fn bind_keys(app: &mut App) {
    app.bind_keys(key_bindings());
    app.bind_keys(ui::note_editor::key_bindings());
    app.bind_keys(ui::note_editor::search_key_bindings());
}

pub fn path_from_file_url(url: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let (_, remainder) = url
        .split_once("://")
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("file"))
        .ok_or_else(|| std::io::Error::other("URL de carpeta inválida"))?;
    let remainder = remainder.split(['?', '#']).next().unwrap_or_default();
    let path = remainder.strip_prefix("localhost").unwrap_or(remainder);
    if !path.starts_with('/') {
        return Err(std::io::Error::other("URL de carpeta inválida"));
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut encoded = path.as_bytes().iter().copied();
    while let Some(byte) = encoded.next() {
        if byte == b'%' {
            let first = encoded.next().and_then(|byte| (byte as char).to_digit(16));
            let second = encoded.next().and_then(|byte| (byte as char).to_digit(16));
            let (Some(first), Some(second)) = (first, second) else {
                return Err(std::io::Error::other("URL de carpeta mal codificada"));
            };
            bytes.push((first * 16 + second) as u8);
        } else {
            bytes.push(byte);
        }
    }
    if bytes.contains(&0) {
        return Err(std::io::Error::other("URL de carpeta inválida"));
    }
    Ok(std::ffi::OsString::from_vec(bytes).into())
}

#[cfg(test)]
mod tests {
    use super::{AstreoView, Generations, LoadPurpose, Screen, live_handles, reload_request};
    use crate::seen::{ContentIdentity, SeenStore};
    use crate::{review::model::ReviewSet, workspace::OpenError};
    use gpui::{WindowHandle, WindowId};
    use std::{path::PathBuf, sync::Arc};

    #[test]
    fn live_restart_keeps_store_callbacks_current() {
        let mut generations = Generations::default();
        let store_generation = generations.store_generation;
        let live_generation = generations.live_generation;

        generations.invalidate_live();
        assert_eq!(generations.store_generation, store_generation);
        assert_ne!(generations.live_generation, live_generation);
        let live_generation = generations.live_generation;

        generations.invalidate_live();
        assert_eq!(generations.store_generation, store_generation);
        assert_ne!(generations.live_generation, live_generation);
        let live_generation = generations.live_generation;

        generations.replace_stores();
        assert_ne!(generations.store_generation, store_generation);
        assert_ne!(generations.live_generation, live_generation);
    }

    #[test]
    fn reload_request_keeps_current_window() {
        let current = WindowHandle::<AstreoView>::new(WindowId::from(7));
        let path = PathBuf::from("/repo");
        let review = Screen::Review(Arc::new(ReviewSet {
            worktree: path.clone(),
            repository: "/repo/.git".into(),
            branch: "main".into(),
            head_commit: None,
            comparison: Default::default(),
            files: Vec::new(),
            last_change: None,
            notice: None,
        }));
        let error = Screen::Error {
            path: path.clone(),
            error: OpenError::Missing(path.clone()),
        };
        for (screen, purpose) in [
            (
                review,
                LoadPurpose::Reload(crate::workspace::compare::CompareTarget::Uncommitted),
            ),
            (error, LoadPurpose::Open),
        ] {
            assert_eq!(
                reload_request(&screen, Some(current)),
                Some((path.clone(), purpose, current))
            );
            assert_eq!(reload_request(&screen, None), None);
        }
        for screen in [Screen::Inicio { loaded: true }, Screen::Loading(path)] {
            assert_eq!(reload_request(&screen, Some(current)), None);
        }
    }

    #[test]
    fn reload_request_keeps_comparison_target() {
        use crate::workspace::compare::{CompareTarget, ComparisonLabel, ResolvedComparison};
        let current = WindowHandle::<AstreoView>::new(WindowId::from(7));
        let path = PathBuf::from("/repo");
        let target = CompareTarget::Branch {
            refname: "refs/heads/main".into(),
        };
        let screen = Screen::Review(Arc::new(ReviewSet {
            worktree: path.clone(),
            repository: "/repo/.git".into(),
            branch: "feature".into(),
            head_commit: None,
            comparison: ResolvedComparison {
                target: target.clone(),
                base: None,
                label: ComparisonLabel::Branch("refs/heads/main".into()),
                commits: Some(2),
            },
            files: Vec::new(),
            last_change: None,
            notice: None,
        }));
        assert_eq!(
            reload_request(&screen, Some(current)),
            Some((path, LoadPurpose::Reload(target), current))
        );
    }

    #[test]
    fn prune_keeps_windows_being_updated() {
        let first = WindowId::from(1);
        let closed = WindowId::from(2);
        let updating = WindowId::from(3);
        let unregistered = WindowId::from(4);
        assert_eq!(
            live_handles(&[first, closed, updating], &[updating, unregistered, first]),
            vec![first, updating]
        );
    }
    #[test]
    fn since_seen_load_keeps_reader_position() {
        use crate::review::model::{FileBody, build_file, build_since_seen};
        use crate::workspace::status::ChangeKind;
        let current = "current\n".repeat(100);
        let mut snapshot: Vec<_> = current.lines().map(str::to_owned).collect();
        snapshot[39] = "seen".into();
        let file = build_file(
            "a".into(),
            ChangeKind::Modified,
            Vec::new(),
            current.into_bytes(),
        )
        .unwrap();
        let mut since = file.clone();
        since.body = FileBody::Text(Arc::new(
            build_since_seen(&file, snapshot.join("\n").into_bytes()).unwrap(),
        ));
        let list = gpui::ListState::new(
            file.text().unwrap().rows.len(),
            gpui::ListAlignment::Top,
            gpui::px(52.),
        );
        list.scroll_to(gpui::ListOffset {
            item_ix: 40,
            offset_in_item: gpui::px(7.),
        });
        let (rows, scroll) = super::replaced_body_rows(
            Some(&file),
            &file.text().unwrap().rows,
            Some(&since),
            false,
            &Default::default(),
            list.logical_scroll_top(),
            &super::NoteRows::default(),
        );
        assert_eq!(
            super::row_line_number(&since, &rows[scroll.item_ix]),
            Some(40)
        );
        assert_eq!(scroll.offset_in_item, gpui::px(7.));
        assert!(scroll.item_ix < rows.len());
    }

    #[test]
    fn since_seen_caches_no_difference() {
        let support = tempfile::tempdir().unwrap();
        let mut store = crate::seen::SeenStore::load_in(
            support.path(),
            "Astreo",
            std::path::Path::new("/repo"),
        )
        .unwrap();
        let file = crate::review::model::build_file(
            "a".into(),
            crate::workspace::status::ChangeKind::Modified,
            b"old".to_vec(),
            b"same".to_vec(),
        )
        .unwrap();
        store
            .mark(&file.path, file.identity, file.content.as_deref())
            .unwrap();
        let key = (file.path.clone(), file.identity);
        let mut cache = super::SinceCache::default();
        let mut reads = 0;
        let first = cache.lookup_or(&key, || {
            reads += 1;
            super::load_since_seen(file.clone(), store.clone()).unwrap()
        });
        let super::SinceLookup::Load(loaded) = first else {
            panic!("first entry must load")
        };
        assert!(loaded.file.is_none());
        cache.insert(key.clone(), loaded.file);
        let second = cache.lookup_or(&key, || {
            reads += 1;
            super::load_since_seen(file, store).unwrap()
        });
        assert!(matches!(second, super::SinceLookup::Cached(None)));
        assert_eq!(reads, 1);
    }

    #[test]
    fn since_seen_cache_drops_the_oldest_file() {
        let mut cache = super::SinceCache::default();
        let identity = crate::seen::ContentIdentity::of(b"x");
        for index in 0..65 {
            cache.insert((format!("file-{index}").into(), identity), None);
        }
        assert!(cache.get(&("file-0".into(), identity)).is_none());
        assert!(cache.get(&("file-1".into(), identity)).is_some());
        assert!(cache.get(&("file-64".into(), identity)).is_some());
    }

    #[test]
    fn invalid_since_seen_snapshot_is_forgotten() {
        let support = tempfile::tempdir().unwrap();
        let mut store = crate::seen::SeenStore::load_in(
            support.path(),
            "Astreo",
            std::path::Path::new("/repo"),
        )
        .unwrap();
        let file = crate::review::model::build_file(
            "a".into(),
            crate::workspace::status::ChangeKind::Modified,
            b"old".to_vec(),
            b"new".to_vec(),
        )
        .unwrap();
        store
            .mark(
                &file.path,
                crate::seen::ContentIdentity::of(b"different"),
                Some(b"different"),
            )
            .unwrap();
        let snapshot = store
            .location()
            .with_extension("")
            .join(store.record(&file.path).unwrap().snapshot.as_ref().unwrap());
        let loaded = super::load_since_seen(file.clone(), {
            let mut store = store;
            store
                .mark(
                    &file.path,
                    crate::seen::ContentIdentity::of(b"wrong"),
                    Some(b"different"),
                )
                .unwrap();
            store
        })
        .unwrap();
        let recovered = loaded.store.unwrap();
        assert!(loaded.file.is_none());
        assert!(loaded.warning.is_some());
        assert!(recovered.record(&file.path).unwrap().snapshot.is_none());
        assert!(recovered.snapshot(&file.path).unwrap().is_none());
        assert!(!snapshot.exists());
    }
    #[test]
    fn notice_slots_clear_independently() {
        let support = tempfile::tempdir().unwrap();
        let mut store =
            SeenStore::load_in(support.path(), "Astreo", std::path::Path::new("/repo")).unwrap();
        let mut notices = super::Notices {
            seen: Some("seen warning".into()),
            since_seen: Some("snapshot error".into()),
            ..Default::default()
        };
        assert_eq!(
            notices.joined().as_deref(),
            Some("seen warning · snapshot error")
        );
        let warning = store
            .mark(std::path::Path::new("a"), ContentIdentity::of(b"a"), None)
            .unwrap();
        notices.saved_mark(&store, warning);
        assert_eq!(notices.joined().as_deref(), Some("snapshot error"));
    }

    #[test]
    fn since_seen_error_keeps_newer_mark() {
        let support = tempfile::tempdir().unwrap();
        let mut store =
            SeenStore::load_in(support.path(), "Astreo", std::path::Path::new("/repo")).unwrap();
        let file = crate::review::model::build_file(
            "a".into(),
            crate::workspace::status::ChangeKind::Modified,
            b"old".to_vec(),
            b"new".to_vec(),
        )
        .unwrap();
        store
            .mark(
                &file.path,
                ContentIdentity::of(b"wrong"),
                Some(b"bad snapshot"),
            )
            .unwrap();
        let loaded = super::load_since_seen(file, store.clone()).unwrap();
        store
            .mark(std::path::Path::new("b"), ContentIdentity::of(b"b"), None)
            .unwrap();
        let mut current = Some(store);
        super::adopt_since_seen_store(&mut current, loaded.store, 0, 1);
        assert!(current.unwrap().record(std::path::Path::new("b")).is_some());
    }
    #[test]
    fn snapshot_permission_error_keeps_the_copy() {
        use std::{fs, os::unix::fs::PermissionsExt, path::Path};
        let support = tempfile::tempdir().unwrap();
        let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let file = crate::review::model::build_file(
            "a".into(),
            crate::workspace::status::ChangeKind::Modified,
            b"old".to_vec(),
            b"new".to_vec(),
        )
        .unwrap();
        store
            .mark(&file.path, ContentIdentity::of(b"seen"), Some(b"seen"))
            .unwrap();
        let snapshot = store
            .location()
            .with_extension("")
            .join(store.record(&file.path).unwrap().snapshot.as_ref().unwrap());
        fs::set_permissions(&snapshot, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&snapshot).is_ok() {
            fs::set_permissions(&snapshot, fs::Permissions::from_mode(0o644)).unwrap();
            eprintln!("skipping: chmod does not prevent reading the snapshot (root)");
            return;
        }
        let loaded = super::load_since_seen(file.clone(), store.clone()).unwrap();
        assert!(snapshot.exists());
        assert!(loaded.file.is_none());
        assert!(!loaded.cacheable);
        assert!(loaded.warning.unwrap().starts_with("Solo lo nuevo:"));
        let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        assert!(saved.record(&file.path).unwrap().snapshot.is_some());
        fs::set_permissions(&snapshot, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(super::load_since_seen(file, saved).unwrap().file.is_some());
    }

    #[test]
    fn refreshing_open_file_rebuilds_rows() {
        use crate::review::{
            live::{self, LiveState},
            model::{Row, build_file},
        };
        use crate::workspace::status::ChangeKind;
        use std::{collections::HashSet, path::Path};
        let support = tempfile::tempdir().unwrap();
        let store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        let before_content = "before\n".repeat(100);
        let after_content = "after\n".repeat(10);
        let before = build_file(
            "b".into(),
            ChangeKind::Modified,
            Vec::new(),
            before_content.into_bytes(),
        )
        .unwrap();
        let after = build_file(
            "b".into(),
            ChangeKind::Modified,
            Vec::new(),
            after_content.into_bytes(),
        )
        .unwrap();
        let review = |file| {
            Arc::new(ReviewSet {
                worktree: "/repo".into(),
                repository: "/repo/.git".into(),
                branch: "main".into(),
                head_commit: None,
                comparison: Default::default(),
                files: vec![file],
                last_change: None,
                notice: None,
            })
        };
        let initial = LiveState::new(review(before.clone()), &store);
        let mut changed = live::merge(&initial, review(after), &store, Some(Path::new("b")));
        let list = gpui::ListState::new(
            before.text().unwrap().rows.len(),
            gpui::ListAlignment::Top,
            gpui::px(52.),
        );
        list.scroll_to(gpui::ListOffset {
            item_ix: 90,
            offset_in_item: gpui::px(7.),
        });
        assert_eq!(changed.show_new(Some(Path::new("b"))), Some(0));
        let next = &changed.display.files[0];
        let (rows, scroll) = super::replaced_body_rows(
            Some(&before),
            &before.text().unwrap().rows,
            Some(next),
            false,
            &HashSet::new(),
            list.logical_scroll_top(),
            &super::NoteRows::default(),
        );
        assert_eq!(next.text().unwrap().lines.len(), 10);
        assert_eq!(rows.len(), next.text().unwrap().rows.len());
        for row in &rows {
            if let Row::Line(index) | Row::GhostFragment(index) = row {
                assert!(*index < 10);
            }
        }
        list.reset(rows.len());
        list.scroll_to(scroll);
        assert_eq!(list.logical_scroll_top().item_ix, rows.len() - 1);

        let (_, same_line) = super::replaced_body_rows(
            Some(&before),
            &before.text().unwrap().rows,
            Some(next),
            false,
            &HashSet::new(),
            gpui::ListOffset {
                item_ix: 5,
                offset_in_item: gpui::px(3.),
            },
            &super::NoteRows::default(),
        );
        assert_eq!(same_line.item_ix, 5);
        assert_eq!(same_line.offset_in_item, gpui::px(3.));
    }
}

#[cfg(test)]
#[path = "../tests/common/compare_live.rs"]
mod compare_live_tests;
