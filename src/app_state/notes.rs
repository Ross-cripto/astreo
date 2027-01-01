use super::*;
use crate::{
    notes::{
        self, Anchor, Note, NoteEvent, NoteState,
        anchor::{self, Resolved},
        export, handoff,
        store::{NewNote, NoteOp, NoteStore, Persistence},
    },
    support::join_notices,
    ui::note_editor::NoteEditor,
};
use std::time::Duration;
pub(super) const NOTE_TASK_POLL_MS: u64 = 20;

const NOTE_SCROLL_ROWS_ABOVE: usize = 2;

fn scroll_target(row: usize) -> usize {
    row.saturating_sub(NOTE_SCROLL_ROWS_ABOVE)
}

pub(super) async fn wait_for_notes_idle(handle: WindowHandle<AstreoView>, cx: &mut AsyncApp) {
    loop {
        let waiting = cx.update(|app| handle.read(app).is_ok_and(AstreoView::notes_worker_busy));
        if !matches!(waiting, Ok(true)) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(NOTE_TASK_POLL_MS))
            .await;
    }
}

pub struct NotesOutcome {
    pub one_shot: Option<String>,
    pub status: Option<String>,
}

impl Notices {
    fn begin_note_action(&mut self) {
        self.notes_action = None;
    }

    pub(super) fn complete_notes(&mut self, outcome: NotesOutcome) {
        self.notes = outcome.status;
        self.notes_action = join_notices(self.notes_action.take(), outcome.one_shot);
    }
}

pub(super) fn persist_and_sync(
    store: &mut NoteStore,
    ops: &[NoteOp],
    review: &ReviewSet,
) -> NotesOutcome {
    let report = store.apply_ops(ops);
    let mut outcome = NotesOutcome {
        one_shot: report.one_shot,
        status: report.status,
    };
    if matches!(store.persistence(), Persistence::Memory(_)) {
        return outcome;
    }
    let exported = export::export_notes(review, store.notes());
    let markdown = export::review_markdown(&review.branch, &exported);
    match handoff::sync(&review.worktree, &review.repository, markdown.as_deref()) {
        Ok(handoff::HandoffOutcome::Foreign) if markdown.is_some() => {
            outcome.status = join_notices(
                outcome.status,
                Some("Ya hay un .astreo/review.md que no escribió Astreo; no se modificó".into()),
            );
        }
        Err(error) => {
            outcome.status = join_notices(
                outcome.status,
                Some(format!("No se pudo actualizar .astreo/review.md: {error}")),
            );
        }
        Ok(_) => {}
    }
    outcome
}

pub struct CapturedNotes {
    pub review: ReviewSet,
    pub store: NoteStore,
    pub queued: Vec<NoteOp>,
}

pub struct CapturedResult {
    pub outcome: Option<NotesOutcome>,
    pub notices: Vec<String>,
}

impl CapturedResult {
    pub(super) fn report(self) -> Option<NotesOutcome> {
        for notice in self.notices {
            eprintln!("Notas al cambiar de worktree: {notice}");
        }
        self.outcome
    }
}

pub fn persist_captured_notes(
    mut captured: CapturedNotes,
    loaded: Option<(&ReviewSet, &mut NoteStore)>,
) -> CapturedResult {
    if let Some((review, store)) = loaded
        && review.worktree == captured.review.worktree
    {
        let mut operations = captured.store.pending_ops().to_vec();
        operations.extend(captured.queued);
        return CapturedResult {
            outcome: Some(persist_and_sync(store, &operations, review)),
            notices: Vec::new(),
        };
    }
    let outcome = persist_and_sync(&mut captured.store, &captured.queued, &captured.review);
    CapturedResult {
        outcome: None,
        notices: [outcome.one_shot, outcome.status]
            .into_iter()
            .flatten()
            .collect(),
    }
}

fn quit_operations(notes: &mut NotesState) -> Vec<NoteOp> {
    notes.quitting = true;
    notes.task.take();
    let mut operations = notes.in_flight.clone();
    operations.extend(notes.queue.drain(..));
    operations
}

struct QuitFlush {
    review: Arc<ReviewSet>,
    store: NoteStore,
    operations: Vec<NoteOp>,
}

fn flush_notes(mut inputs: QuitFlush) -> Vec<String> {
    let outcome = persist_and_sync(&mut inputs.store, &inputs.operations, &inputs.review);
    [outcome.one_shot, outcome.status]
        .into_iter()
        .flatten()
        .collect()
}

pub enum ComposerTarget {
    New { path: PathBuf, anchor: Anchor },
    Edit { id: u64 },
}

pub struct Composer {
    target: ComposerTarget,
    pub editor: Entity<NoteEditor>,
    content_height: Pixels,
    _observation: Subscription,
}

impl ComposerTarget {
    fn note_closed(&self, store: &NoteStore) -> bool {
        match self {
            Self::New { .. } => false,
            Self::Edit { id } => !store.is_open(*id),
        }
    }
}

fn composer_note_closed(notes: &NotesState) -> bool {
    notes
        .composer
        .as_ref()
        .is_some_and(|composer| composer.target().note_closed(&notes.store))
}

impl Composer {
    pub fn target(&self) -> &ComposerTarget {
        &self.target
    }

    pub fn editing_id(&self) -> Option<u64> {
        match self.target {
            ComposerTarget::New { .. } => None,
            ComposerTarget::Edit { id } => Some(id),
        }
    }

    pub fn location<'a>(&'a self, store: &'a NoteStore) -> Option<(&'a Path, &'a Anchor)> {
        match &self.target {
            ComposerTarget::New { path, anchor } => Some((path, anchor)),
            ComposerTarget::Edit { id } => store
                .notes()
                .iter()
                .find(|note| note.id == *id)
                .map(|note| (note.path.as_path(), &note.anchor)),
        }
    }
}
pub struct NotesPage {
    pub selected: Option<u64>,
    pub copied: bool,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
}
pub struct NoteMenu {
    pub id: u64,
    pub position: Point<Pixels>,
}

pub struct NotesState {
    pub store: NoteStore,
    persisted: NoteStore,
    queue: VecDeque<NoteOp>,
    in_flight: Vec<NoteOp>,
    task: Option<Task<()>>,
    sync_requested: bool,
    quitting: bool,
    pub composer: Option<Composer>,
    pub current: Option<u64>,
    pub menu: Option<NoteMenu>,
    navigation_position: Option<anchor::NoteOrderKey>,
    pub page: Option<NotesPage>,
}
impl NotesState {
    fn has_unsaved_ops(&self) -> bool {
        !self.persisted.pending_ops().is_empty() || !self.queue.is_empty()
    }

    fn capture_pending_notes(&self, review: ReviewSet) -> Option<CapturedNotes> {
        if !self.has_unsaved_ops() {
            return None;
        }
        Some(CapturedNotes {
            review,
            store: self.persisted.clone(),
            queued: self.queue.iter().cloned().collect(),
        })
    }

    fn replay_queue(&mut self) -> Vec<String> {
        let mut rejections = Vec::new();
        for operation in &self.queue {
            if let Err(error) = self.store.apply(operation) {
                rejections.push(error.to_string());
            }
        }
        rejections
    }

    fn drop_vanished_targets(&mut self) -> bool {
        let composer_closed = composer_note_closed(self);
        if composer_closed {
            self.composer = None;
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| !self.store.notes().iter().any(|note| note.id == menu.id))
        {
            self.menu = None;
        }
        composer_closed
    }

    fn record_composer_height(&mut self, height: Pixels) -> bool {
        let Some(composer) = &mut self.composer else {
            return false;
        };
        if composer.content_height == height {
            return false;
        }
        composer.content_height = height;
        true
    }

    fn position_of_current(&self, review: Option<&ReviewSet>) -> Option<anchor::NoteOrderKey> {
        let review = review?;
        let id = self.current?;
        let note = self.store.notes().iter().find(|note| note.id == id)?;
        Some(anchor::ordering_key(review, note))
    }

    fn reconcile_current(&mut self, previous_position: Option<anchor::NoteOrderKey>) {
        let Some(id) = self.current else {
            return;
        };
        if self.store.is_open(id) {
            return;
        }
        self.navigation_position = previous_position;
        self.current = None;
    }

    pub fn new(store: NoteStore) -> Self {
        Self {
            persisted: store.clone(),
            store,
            queue: VecDeque::new(),
            in_flight: Vec::new(),
            task: None,
            sync_requested: true,
            quitting: false,
            composer: None,
            current: None,
            menu: None,
            navigation_position: None,
            page: None,
        }
    }
}
#[derive(Default)]
pub struct NoteRows {
    pub notes: Vec<(u64, Resolved)>,
    pub composer: Option<Resolved>,
}
impl NoteRows {
    pub(super) fn has_line(&self, index: usize) -> bool {
        self.notes.iter().any(
            |(_, resolved)| matches!(resolved, Resolved::Line {index: line, ..} if *line == index),
        ) || matches!(self.composer, Some(Resolved::Line {index: line, ..}) if line == index)
    }
    pub(super) fn append_at(&self, index: Option<usize>, rows: &mut Vec<Row>) {
        fn same_position(resolved: Resolved, index: Option<usize>) -> bool {
            match resolved {
                Resolved::File => index.is_none(),
                Resolved::Line { index: line, .. } => index == Some(line),
            }
        }
        for (id, position) in &self.notes {
            if same_position(*position, index) {
                rows.push(Row::Note(*id));
            }
        }
        if self
            .composer
            .is_some_and(|position| same_position(position, index))
        {
            rows.push(Row::Composer);
        }
    }
}

impl AstreoView {
    fn latest_review(&self) -> Option<Arc<ReviewSet>> {
        self.live
            .as_ref()
            .map(|live| live.review.clone())
            .or_else(|| self.review())
    }
    pub(super) fn notes_worker_busy(&self) -> bool {
        self.notes
            .as_ref()
            .is_some_and(|notes| notes.task.is_some() || !notes.queue.is_empty())
    }
    pub(super) fn notes_busy(&self) -> bool {
        self.notes_worker_busy()
            || self
                .notes
                .as_ref()
                .is_some_and(|notes| !notes.persisted.pending_ops().is_empty())
    }

    pub(super) fn capture_pending_notes(&self) -> Option<CapturedNotes> {
        let notes = self.notes.as_ref()?;
        // The deep ReviewSet clone is only worth paying when something is unsaved.
        if !notes.has_unsaved_ops() {
            return None;
        }
        notes.capture_pending_notes((*self.latest_review()?).clone())
    }

    pub(super) fn close_after_notes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.notes_busy() {
            self.stop_live();
            return true;
        }
        self.request_notes_sync(cx);
        let Some(handle) = root_handle(window) else {
            return false;
        };
        cx.spawn(async move |_, cx| {
            wait_for_notes_idle(handle, cx).await;
            let _ = handle.update(cx, |view, window, _| {
                view.stop_live();
                window.remove_window();
            });
        })
        .detach();
        false
    }
    fn quit_flush_inputs(&mut self) -> Option<QuitFlush> {
        let review = self.latest_review()?;
        let notes = self.notes.as_mut()?;
        let operations = quit_operations(notes);
        Some(QuitFlush {
            review,
            store: notes.persisted.clone(),
            operations,
        })
    }

    pub(super) fn finish_notes_on_quit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = ()> + use<> {
        let inputs = self.quit_flush_inputs();
        let executor = cx.background_executor().clone();
        async move {
            if let Some(inputs) = inputs {
                let notices = executor.spawn(async move { flush_notes(inputs) }).await;
                for notice in notices {
                    eprintln!("Notas al cerrar: {notice}");
                }
            }
        }
    }
    pub fn open_note_count(&self) -> usize {
        self.notes.as_ref().map_or(0, |notes| {
            notes
                .store
                .notes()
                .iter()
                .filter(|note| note.state == NoteState::Open)
                .count()
        })
    }
    pub fn notes_page_open(&self) -> bool {
        self.notes
            .as_ref()
            .is_some_and(|notes| notes.page.is_some())
    }
    pub(super) fn note_rows(&self) -> NoteRows {
        let Some(file) = self.shown_file() else {
            return NoteRows::default();
        };
        let Some(notes) = &self.notes else {
            return NoteRows::default();
        };
        let lines = file.text().map_or(&[][..], |text| text.lines.as_slice());
        let mut ordered = Vec::new();
        for note in notes.store.notes() {
            if note.path == file.path
                && notes
                    .composer
                    .as_ref()
                    .is_none_or(|composer| composer.editing_id() != Some(note.id))
            {
                let resolved = anchor::resolve(&note.anchor, lines);
                ordered.push((note, resolved));
            }
        }
        ordered.sort_by_key(|(note, resolved)| {
            let number = match resolved {
                Resolved::File => 0,
                Resolved::Line { number, .. } => *number,
            };
            (number, note.created_at, note.id)
        });
        NoteRows {
            notes: ordered
                .into_iter()
                .map(|(note, resolved)| (note.id, resolved))
                .collect(),
            composer: notes
                .composer
                .as_ref()
                .and_then(|composer| composer.location(&notes.store))
                .filter(|(path, _)| *path == file.path)
                .map(|(_, anchor)| anchor::resolve(anchor, lines)),
        }
    }

    fn resplice_composer_row(&mut self) {
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Composer))
        {
            let scroll = self.list.logical_scroll_top();
            self.list.splice(index..index + 1, 1);
            self.list.scroll_to(scroll);
        }
    }

    fn rebuild_note_rows(&mut self, cx: &mut Context<Self>) {
        let scroll = self.list.logical_scroll_top();
        self.rebuild_rows();
        self.list.scroll_to(scroll);
        cx.notify();
    }
    pub fn composer_focused(&self, window: &Window, cx: &App) -> bool {
        self.notes
            .as_ref()
            .and_then(|notes| notes.composer.as_ref())
            .is_some_and(|composer| composer.editor.read(cx).focus_handle.is_focused(window))
    }
    pub fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.previous {
            return;
        }
        let Some(file) = self.shown_file() else {
            return;
        };
        let path = file.path.clone();
        let anchor = file
            .text()
            .and_then(|text| anchor::composer_anchor(text, self.current_section))
            .unwrap_or(Anchor::File);
        self.open_composer(path, anchor, None, window, cx);
    }
    pub fn open_composer_at_line(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.previous {
            return;
        }
        let Some(file) = self.shown_file() else {
            return;
        };
        let Some(line) = file.text().and_then(|text| text.lines.get(index)) else {
            return;
        };
        let path = file.path.clone();
        let anchor = Anchor::Line {
            number: line.number,
            text: line.text.clone(),
        };
        self.open_composer(path, anchor, None, window, cx);
    }
    fn open_composer(
        &mut self,
        path: PathBuf,
        anchor: Anchor,
        editing: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(notes) = &self.notes else {
            return;
        };
        if let Some(composer) = &notes.composer
            && !composer.editor.read(cx).text().trim().is_empty()
        {
            let Some((path, _)) = composer.location(&notes.store) else {
                return;
            };
            let path = path.to_owned();
            let focus = composer.editor.read(cx).focus_handle.clone();
            if self.shown_file().is_none_or(|file| file.path != path)
                && let Some(index) = self
                    .review()
                    .and_then(|review| review.files.iter().position(|file| file.path == path))
            {
                self.select(index, 0, cx);
            }
            self.notices.begin_note_action();
            self.show_composer(cx);
            window.focus(&focus);
            return;
        }
        let text = editing
            .and_then(|id| notes.store.notes().iter().find(|note| note.id == id))
            .map(|note| note.body.clone())
            .unwrap_or_default();
        self.notices.begin_note_action();
        let editor = cx.new(|cx| NoteEditor::new(text, cx));
        let content_height = editor.read(cx).content_height();
        let observation = cx.observe(&editor, |view, editor, cx| {
            let height = editor.read(cx).content_height();
            if let Some(notes) = &mut view.notes
                && notes.record_composer_height(height)
            {
                view.resplice_composer_row();
            }
            cx.notify();
        });
        window.focus(&editor.read(cx).focus_handle);
        if let Some(notes) = &mut self.notes {
            notes.composer = Some(Composer {
                target: match editing {
                    Some(id) => ComposerTarget::Edit { id },
                    None => ComposerTarget::New { path, anchor },
                },
                editor,
                content_height,
                _observation: observation,
            });
            notes.menu = None;
        }
        self.rebuild_note_rows(cx);
        self.show_composer(cx);
    }
    fn show_composer(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Composer))
        {
            self.list.scroll_to(ListOffset {
                item_ix: scroll_target(index),
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }
    pub fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = self
            .notes
            .as_ref()
            .and_then(|notes| notes.composer.as_ref())
        else {
            return;
        };
        let editor = composer.editor.read(cx);
        if editor.composing() {
            cx.propagate();
            return;
        }
        if editor.text().trim().is_empty() {
            return;
        }
        let body = editor.text().to_owned();
        let op = match composer.target() {
            ComposerTarget::Edit { id } => NoteOp::Edit {
                id: *id,
                body,
                at: notes::now(),
            },
            ComposerTarget::New { path, anchor } => NoteOp::Add(NewNote {
                id: notes::new_id(),
                path: path.clone(),
                anchor: anchor.clone(),
                body,
                at: notes::now(),
            }),
        };
        if self.enqueue_note_op(op, cx) {
            if let Some(notes) = &mut self.notes {
                notes.composer = None;
            }
            self.rebuild_note_rows(cx);
            window.focus(&self.focus);
        }
    }
    pub fn cancel_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(notes) = &mut self.notes {
            if notes.menu.take().is_some() {
                cx.notify();
                return;
            }
            notes.composer = None;
        }
        self.rebuild_note_rows(cx);
        window.focus(&self.focus);
    }
    pub fn edit_note(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let note = self
            .notes
            .as_ref()
            .and_then(|notes| notes.store.notes().iter().find(|note| note.id == id))
            .cloned();
        if let Some(note) = note
            && notes::can_edit(note.state)
        {
            if self.notes_page_open() {
                self.open_note_in_code(id, window, cx);
            }
            self.open_composer(note.path, note.anchor, Some(id), window, cx);
        }
    }
    pub fn apply_note_event(&mut self, id: u64, event: NoteEvent, cx: &mut Context<Self>) {
        if let Some(notes) = &mut self.notes {
            notes.menu = None;
            if notes
                .composer
                .as_ref()
                .is_some_and(|composer| composer.editing_id() == Some(id))
            {
                notes.composer = None;
            }
        }
        self.enqueue_note_op(
            NoteOp::Apply {
                id,
                event,
                at: notes::now(),
            },
            cx,
        );
    }
    fn enqueue_note_op(&mut self, op: NoteOp, cx: &mut Context<Self>) -> bool {
        self.notices.begin_note_action();
        let review = self.review();
        let Some(notes) = &mut self.notes else {
            return false;
        };
        let previous_position = notes.position_of_current(review.as_deref());
        if let Err(error) = notes.store.apply(&op) {
            self.notices.notes_action = Some(error.to_string());
            cx.notify();
            return false;
        }
        notes.reconcile_current(previous_position);
        notes.queue.push_back(op);
        self.reconcile_page_selection();
        self.rebuild_note_rows(cx);
        self.spawn_note_task(cx);
        true
    }
    pub(super) fn request_notes_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(notes) = &mut self.notes {
            notes.sync_requested = true;
        }
        self.spawn_note_task(cx);
    }
    fn spawn_note_task(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.latest_review() else {
            return;
        };
        let keep_alive = cx.entity();
        let Some(notes) = &mut self.notes else {
            return;
        };
        if notes.quitting
            || notes.task.is_some()
            || (notes.queue.is_empty() && !notes.sync_requested)
        {
            return;
        }
        let operations: Vec<_> = notes.queue.drain(..).collect();
        notes.sync_requested = false;
        notes.in_flight = operations.clone();
        let mut store = notes.persisted.clone();
        let store_generation = self.generations.store_generation;
        let task = cx.background_executor().spawn(async move {
            let notice = persist_and_sync(&mut store, &operations, &review);
            (store, notice)
        });
        notes.task = Some(cx.spawn(async move |_, cx| {
            let (store, notice) = task.await;
            let _ = keep_alive.update(cx, |view, cx| {
                if view.generations.store_generation != store_generation {
                    return;
                }
                view.finish_note_task(store, notice, cx);
            });
        }));
    }
    fn finish_note_task(
        &mut self,
        store: NoteStore,
        outcome: NotesOutcome,
        cx: &mut Context<Self>,
    ) {
        let review = self.review();
        let Some(notes) = &mut self.notes else {
            return;
        };
        let previous_position = notes.position_of_current(review.as_deref());
        notes.task = None;
        notes.in_flight.clear();
        notes.persisted = store.clone();
        notes.store = store;
        for message in notes.replay_queue() {
            self.notices.notes_action =
                join_notices(self.notices.notes_action.take(), Some(message));
        }
        if notes.drop_vanished_targets() {
            self.notices.notes_action = join_notices(
                self.notices.notes_action.take(),
                Some("La nota que editabas ya no está abierta".into()),
            );
        }
        notes.reconcile_current(previous_position);
        self.notices.complete_notes(outcome);
        self.reconcile_page_selection();
        self.rebuild_note_rows(cx);
        self.spawn_note_task(cx);
    }

    pub fn navigate_note(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.review() else {
            return;
        };
        let Some(notes) = &self.notes else {
            return;
        };
        if let Some(id) = anchor::navigation_from_position(
            &review,
            notes.store.notes(),
            notes.current,
            notes.navigation_position.as_ref(),
            forward,
        ) {
            self.open_note_in_code(id, window, cx);
        }
    }
    pub fn open_note_in_code(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.review() else {
            return;
        };
        let Some(note) = self
            .notes
            .as_ref()
            .and_then(|notes| notes.store.notes().iter().find(|note| note.id == id))
        else {
            return;
        };
        let Some(file_index) = review.files.iter().position(|file| file.path == note.path) else {
            return;
        };
        let anchor = note.anchor.clone();
        if let Some(notes) = &mut self.notes {
            notes.page = None;
            notes.current = Some(id);
            notes.navigation_position = None;
            notes.menu = None;
        }
        self.select(file_index, 0, cx);
        let position = self
            .shown_file()
            .and_then(|file| file.text())
            .map(|text| anchor::resolve(&anchor, &text.lines))
            .unwrap_or(Resolved::File);
        if let Resolved::Line { index, .. } = position
            && let Some(text) = self.shown_file().and_then(|file| file.text())
        {
            self.current_section = text
                .sections
                .iter()
                .position(|section| section.range.contains(&index))
                .unwrap_or(0);
        }
        let line_row = match position {
            Resolved::File => self
                .rows
                .iter()
                .position(|row| matches!(row, Row::Note(candidate) if *candidate == id)),
            Resolved::Line { index, .. } => self
                .rows
                .iter()
                .position(|row| matches!(row, Row::Line(line) if *line == index)),
        }
        .unwrap_or(0);
        self.list.scroll_to(ListOffset {
            item_ix: scroll_target(line_row),
            offset_in_item: px(0.),
        });
        window.focus(&self.focus);
        cx.notify();
    }
    pub fn toggle_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(notes) = &mut self.notes else {
            return;
        };
        if notes.page.take().is_some() {
            window.focus(&self.focus);
        } else {
            self.notices.begin_note_action();
            let focus = cx.focus_handle();
            window.focus(&focus);
            notes.page = Some(NotesPage {
                selected: None,
                copied: false,
                focus,
                scroll: ScrollHandle::new(),
            });
        }
        notes.menu = None;
        self.reconcile_page_selection();
        self.set_previous(false, cx);
        cx.notify();
    }
    pub fn page_notes(&self) -> Vec<Note> {
        let Some(review) = self.latest_review() else {
            return vec![];
        };
        let Some(notes) = &self.notes else {
            return vec![];
        };
        let mut ordered = anchor::ordered_notes(&review, notes.store.notes());
        ordered.sort_by_key(|note| note.state == NoteState::Resolved);
        ordered.into_iter().cloned().collect()
    }
    fn reconcile_page_selection(&mut self) {
        let ordered = self.page_notes();
        if let Some(page) = self.notes.as_mut().and_then(|notes| notes.page.as_mut())
            && page
                .selected
                .is_none_or(|id| !ordered.iter().any(|note| note.id == id))
        {
            page.selected = ordered.first().map(|note| note.id);
        }
    }
    pub(super) fn move_page_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let ordered = self.page_notes();
        let open = self.open_note_count();
        let layout = ui::notes_page::page_layout(open, ordered.len() - open, open > 0);
        if let Some(page) = self.notes.as_mut().and_then(|notes| notes.page.as_mut())
            && !ordered.is_empty()
        {
            let current = page
                .selected
                .and_then(|id| ordered.iter().position(|note| note.id == id))
                .unwrap_or(0);
            let next = if down {
                (current + 1).min(ordered.len() - 1)
            } else {
                current.saturating_sub(1)
            };
            page.selected = Some(ordered[next].id);
            page.scroll.scroll_to_item(layout.note_item(next));
        }
        cx.notify();
    }
    pub(super) fn open_page_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .notes
            .as_ref()
            .and_then(|notes| notes.page.as_ref())
            .and_then(|page| page.selected);
        if let Some(id) = selected {
            self.open_note_in_code(id, window, cx);
        }
    }
    pub fn open_note_ids(&self) -> Vec<u64> {
        let Some(review) = self.review() else {
            return vec![];
        };
        let Some(notes) = &self.notes else {
            return vec![];
        };
        anchor::ordered_notes(&review, notes.store.notes())
            .into_iter()
            .filter(|note| {
                notes.store.is_open(note.id)
                    && review.files.iter().any(|file| file.path == note.path)
            })
            .map(|note| note.id)
            .collect()
    }
    pub fn copy_note(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(notes) = &mut self.notes {
            notes.menu = None;
        }
        let Some(review) = self.latest_review() else {
            return;
        };
        let note = self
            .notes
            .as_ref()
            .and_then(|notes| notes.store.notes().iter().find(|note| note.id == id))
            .cloned();
        let Some(note) = note else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { export::single_note(&export::resolved_note(&review, &note)) });
        cx.spawn(async move |_, cx| {
            let text = task.await;
            let _ = cx.update(|app| app.write_to_clipboard(ClipboardItem::new_string(text)));
        })
        .detach();
    }
    pub fn copy_prompt(&mut self, cx: &mut Context<Self>) {
        if self.open_note_count() == 0 {
            return;
        }
        let Some(review) = self.latest_review() else {
            return;
        };
        let Some(notes) = &self.notes else {
            return;
        };
        let notes = notes.store.notes().to_vec();
        let store_generation = self.generations.store_generation;
        let task = cx.background_executor().spawn(async move {
            export::prompt(&review.branch, &export::export_notes(&review, &notes))
        });
        cx.spawn(async move |entity, cx| {
            let text = task.await;
            let _ = entity.update(cx, |view, cx| {
                if view.generations.store_generation != store_generation {
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                if let Some(page) = view.notes.as_mut().and_then(|notes| notes.page.as_mut()) {
                    page.copied = true;
                }
                cx.notify();
            });
            cx.background_executor()
                .timer(Duration::from_secs(NOTES_COPY_FEEDBACK_SECONDS))
                .await;
            let _ = entity.update(cx, |view, cx| {
                if view.generations.store_generation != store_generation {
                    return;
                }
                if let Some(page) = view.notes.as_mut().and_then(|notes| notes.page.as_mut()) {
                    page.copied = false;
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn save_notes_markdown(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.latest_review() else {
            return;
        };
        let Some(notes) = &self.notes else {
            return;
        };
        let notes = notes.store.notes().to_vec();
        self.notices.begin_note_action();
        let task = cx.background_executor().spawn(async move {
            let markdown =
                export::saved_markdown(&review.branch, &export::export_notes(&review, &notes));
            let home = dirs::home_dir().unwrap_or_else(|| review.worktree.clone());
            let downloads = home.join("Downloads");
            let directory = if downloads.is_dir() { downloads } else { home };
            (
                markdown,
                directory,
                format!("notas-{}.md", review.branch.replace('/', "-")),
            )
        });
        cx.spawn(async move |entity, cx| {
            let (Some(text), directory, name) = task.await else {
                return;
            };
            let Ok(receiver) = cx.update(|app| app.prompt_for_new_path(&directory, Some(&name)))
            else {
                return;
            };
            let result = match receiver.await {
                Ok(Ok(Some(path))) => {
                    cx.background_executor()
                        .spawn(async move { handoff::save_markdown(&path, &text) })
                        .await
                }
                Ok(Ok(None)) => return,
                Ok(Err(error)) => Err(std::io::Error::other(error)),
                Err(error) => Err(std::io::Error::other(error)),
            };
            if let Err(error) = result {
                let _ = entity.update(cx, |view, cx| {
                    view.notices.notes_action = join_notices(
                        view.notices.notes_action.take(),
                        Some(format!("No se pudo guardar .md: {error}")),
                    );
                    cx.notify();
                });
            }
        })
        .detach();
    }
    pub fn toggle_note_menu(&mut self, id: u64, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(notes) = &mut self.notes {
            notes.menu = if notes.menu.as_ref().is_some_and(|menu| menu.id == id) {
                None
            } else {
                Some(NoteMenu { id, position })
            };
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, FileBody, HashSet, NoteRows, Resolved, Row, body_rows};
    use crate::review::model::build_file;
    use crate::workspace::status::ChangeKind;
    use std::collections::VecDeque;
    fn review_for(worktree: &std::path::Path) -> super::ReviewSet {
        super::ReviewSet {
            worktree: worktree.into(),
            repository: worktree.join(".git"),
            branch: "main".into(),
            head_commit: None,
            comparison: Default::default(),
            files: vec![],
            last_change: None,
            notice: None,
        }
    }

    fn new_note() -> super::NoteOp {
        super::NoteOp::Add(super::NewNote {
            id: 1,
            path: "a.rs".into(),
            anchor: super::Anchor::File,
            body: "Fix".into(),
            at: 100,
        })
    }

    fn queued_operations() -> VecDeque<super::NoteOp> {
        VecDeque::from([
            super::NoteOp::Add(super::NewNote {
                id: 2,
                path: "b.rs".into(),
                anchor: super::Anchor::File,
                body: "second".into(),
                at: 100,
            }),
            super::NoteOp::Edit {
                id: 1,
                body: "edited".into(),
                at: 200,
            },
        ])
    }

    #[test]
    fn quit_operations_take_in_flight_then_queue() {
        let worktree = tempfile::tempdir().unwrap();
        let mut notes = super::NotesState::new(super::NoteStore::memory(worktree.path(), "test"));
        notes.in_flight = vec![new_note()];
        notes.queue = queued_operations();
        let operations = super::quit_operations(&mut notes);
        assert_eq!(operations.len(), 3);
        assert!(matches!(&operations[0], super::NoteOp::Add(note) if note.id == 1));
        assert!(matches!(&operations[1], super::NoteOp::Add(note) if note.id == 2));
        assert!(
            matches!(&operations[2], super::NoteOp::Edit { id: 1, body, at: 200 } if body == "edited")
        );
        assert!(notes.queue.is_empty());
        assert!(notes.quitting);
        assert!(notes.task.is_none());
    }

    #[test]
    fn capture_pending_notes_keeps_pending_and_queue() {
        let support = tempfile::tempdir().unwrap();
        let worktree = tempfile::tempdir().unwrap();
        let mut store =
            super::NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        crate::support::block_store_directory(store.location().parent().unwrap());
        store.apply_ops(&[new_note()]);
        let mut notes = super::NotesState::new(store);
        notes.queue = queued_operations();
        notes.queue.pop_back();
        let captured = notes
            .capture_pending_notes(review_for(worktree.path()))
            .unwrap();
        assert_eq!(captured.review.worktree, worktree.path());
        assert!(matches!(captured.store.pending_ops(), [super::NoteOp::Add(note)] if note.id == 1));
        assert!(matches!(captured.queued.as_slice(), [super::NoteOp::Add(note)] if note.id == 2));
        assert_eq!(notes.queue.len(), 1);
    }

    #[test]
    fn quit_flush_persists_in_flight_and_queued_ops_once() {
        let support = tempfile::tempdir().unwrap();
        let worktree = tempfile::tempdir().unwrap();
        let common = tempfile::tempdir().unwrap();
        let mut review = review_for(worktree.path());
        review.repository = common.path().into();
        let persisted =
            super::NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        let mut notes = super::NotesState::new(persisted);
        notes.in_flight = vec![new_note()];
        notes.queue = queued_operations();
        let inputs = super::QuitFlush {
            review: Arc::new(review),
            operations: super::quit_operations(&mut notes),
            store: notes.persisted.clone(),
        };
        assert!(super::flush_notes(inputs).is_empty());
        let disk = super::NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        assert_eq!(disk.notes().len(), 2);
        assert_eq!(disk.notes()[0].id, 1);
        assert_eq!(disk.notes()[0].body, "edited");
        assert_eq!(disk.notes()[1].id, 2);
        assert_eq!(disk.notes()[1].body, "second");
        let markdown = std::fs::read_to_string(worktree.path().join(".astreo/review.md")).unwrap();
        assert_eq!(markdown.matches("edited").count(), 1);
        assert_eq!(markdown.matches("second").count(), 1);
    }

    #[test]
    fn markdown_save_failure_keeps_pending_notice() {
        let mut notices = super::Notices {
            notes_action: Some("índice recuperado".into()),
            ..Default::default()
        };
        notices.complete_notes(super::NotesOutcome {
            one_shot: Some("No se pudo guardar .md".into()),
            status: None,
        });
        assert_eq!(
            notices.notes_action,
            Some(format!(
                "índice recuperado{}No se pudo guardar .md",
                crate::support::NOTICE_SEPARATOR
            ))
        );
        notices.begin_note_action();
        assert_eq!(notices.notes_action, None);
    }

    #[test]
    fn notes_action_keeps_one_shot_notice_across_syncs() {
        let mut notices = super::Notices::default();
        notices.complete_notes(super::NotesOutcome {
            one_shot: Some("índice recuperado".into()),
            status: Some("estado".into()),
        });
        notices.complete_notes(super::NotesOutcome {
            one_shot: None,
            status: None,
        });
        assert_eq!(notices.notes_action.as_deref(), Some("índice recuperado"));
        assert_eq!(notices.notes, None);
        notices.begin_note_action();
        assert_eq!(notices.notes_action, None);
    }

    #[test]
    fn persist_and_sync_skips_review_when_in_memory() {
        let support = tempfile::tempdir().unwrap();
        let worktree = tempfile::tempdir().unwrap();
        let mut store =
            super::NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        let directory = store.location().parent().unwrap().to_owned();
        crate::support::block_store_directory(&directory);
        let outcome =
            super::persist_and_sync(&mut store, &[new_note()], &review_for(worktree.path()));
        assert!(outcome.status.unwrap().contains("Notas en memoria"));
        assert!(!worktree.path().join(".astreo").exists());
    }

    #[test]
    fn persist_and_sync_joins_handoff_failure() {
        let support = tempfile::tempdir().unwrap();
        let worktree = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), worktree.path().join(".astreo")).unwrap();
        let mut store =
            super::NoteStore::load_in(support.path(), "Astreo", worktree.path()).unwrap();
        let outcome = super::persist_and_sync(
            &mut store,
            &[super::NoteOp::Edit {
                id: 99,
                body: "missing".into(),
                at: 200,
            }],
            &review_for(worktree.path()),
        );
        assert!(outcome.one_shot.unwrap().contains("Una nota ya no existe"));
        assert!(
            outcome
                .status
                .unwrap()
                .contains("No se pudo actualizar .astreo/review.md")
        );
    }

    #[test]
    fn composer_closes_when_its_note_is_not_open() {
        let mut notes = super::NotesState::new(super::NoteStore::memory(
            std::path::Path::new("/repo"),
            "test",
        ));
        notes.store.apply(&new_note()).unwrap();
        let edit = super::ComposerTarget::Edit { id: 1 };
        assert!(!edit.note_closed(&notes.store));
        notes
            .store
            .apply(&super::NoteOp::Apply {
                id: 1,
                event: super::NoteEvent::Resolve,
                at: 200,
            })
            .unwrap();
        assert!(edit.note_closed(&notes.store));
        notes
            .store
            .apply(&super::NoteOp::Apply {
                id: 1,
                event: super::NoteEvent::Delete,
                at: 201,
            })
            .unwrap();
        assert!(edit.note_closed(&notes.store));
        assert!(
            !super::ComposerTarget::New {
                path: "a.rs".into(),
                anchor: super::Anchor::File
            }
            .note_closed(&notes.store)
        );
    }

    #[test]
    fn drop_vanished_targets_drops_deleted_menu() {
        let mut notes = super::NotesState::new(super::NoteStore::memory(
            std::path::Path::new("/repo"),
            "test",
        ));
        notes.store.apply(&new_note()).unwrap();
        notes.menu = Some(super::NoteMenu {
            id: 1,
            position: super::point(super::px(0.), super::px(0.)),
        });
        assert!(!notes.drop_vanished_targets());
        assert!(notes.menu.is_some());
        notes
            .store
            .apply(&super::NoteOp::Apply {
                id: 1,
                event: super::NoteEvent::Delete,
                at: 200,
            })
            .unwrap();
        assert!(!notes.drop_vanished_targets());
        assert!(notes.menu.is_none());
    }

    #[test]
    fn note_rows_follow_their_lines() {
        let mut file = build_file(
            "a.txt".into(),
            ChangeKind::Modified,
            b"a\nb\nc\n".to_vec(),
            b"a\nb\nnew\n".to_vec(),
        )
        .unwrap();
        let FileBody::Text(text) = &mut file.body else {
            panic!()
        };
        Arc::make_mut(text).rows = vec![Row::Fold { range: 0..2 }, Row::Line(2)];
        let notes = NoteRows {
            notes: vec![
                (1, Resolved::File),
                (
                    2,
                    Resolved::Line {
                        index: 1,
                        number: 2,
                        lost: false,
                    },
                ),
            ],
            composer: Some(Resolved::Line {
                index: 2,
                number: 3,
                lost: false,
            }),
        };
        let rows = body_rows(Some(&file), false, &HashSet::new(), &notes);
        assert!(matches!(rows[0], Row::Note(1)));
        assert!(matches!(rows[1], Row::Line(0)));
        assert!(matches!(rows[2], Row::Line(1)));
        assert!(matches!(rows[3], Row::Note(2)));
        assert!(matches!(rows[4], Row::Line(2)));
        assert!(matches!(rows[5], Row::Composer));
        assert!(
            body_rows(Some(&file), true, &HashSet::new(), &notes)
                .iter()
                .all(|row| !matches!(row, Row::Note(_) | Row::Composer))
        );
    }
}
