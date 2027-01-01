use super::{controls::text_run, theme::*};
use crate::app_state::{CancelNote, NewLine, SaveNote};
use gpui::{prelude::*, *};
use std::{borrow::Cow, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    note_editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Up,
        Down,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy
    ]
);

enum VerticalDirection {
    Up,
    Down,
}
enum SelectionMode {
    Move,
    Extend,
}
enum WordDirection {
    Backward,
    Forward,
}

const NOTE_PLACEHOLDER: &str = "Escribe una nota para el agente…";
const SEARCH_PLACEHOLDER: &str = "Buscar una rama, un commit o un worktree";

#[derive(Clone, Copy)]
enum EditorMode {
    Note,
    Search,
}
impl EditorMode {
    fn normalize_text(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Note => Cow::Borrowed(text),
            Self::Search => {
                if text.contains(['\n', '\r']) {
                    Cow::Owned(text.replace(['\n', '\r'], " "))
                } else {
                    Cow::Borrowed(text)
                }
            }
        }
    }
    fn placeholder(self) -> &'static str {
        match self {
            Self::Note => NOTE_PLACEHOLDER,
            Self::Search => SEARCH_PLACEHOLDER,
        }
    }
    fn key_context(self) -> &'static str {
        match self {
            Self::Note => "NoteEditor",
            Self::Search => "SearchField",
        }
    }
    fn text_size(self) -> f32 {
        match self {
            Self::Note => BODY_SIZE,
            Self::Search => SEARCH_TEXT_SIZE,
        }
    }
    fn text_color(self) -> Rgba {
        match self {
            Self::Note => NOTE_INK,
            Self::Search => INK,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditorText {
    text: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
}
impl EditorText {
    pub fn new(text: String) -> Self {
        let end = text.len();
        Self {
            text,
            selected_range: end..end,
            selection_reversed: false,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }
    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }
    pub fn move_to(&mut self, offset: usize) {
        let offset = floor_char_boundary(&self.text, offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
    }
    pub fn select_to(&mut self, offset: usize) {
        let offset = floor_char_boundary(&self.text, offset);
        let anchor = if self.selection_reversed {
            self.selected_range.end
        } else {
            self.selected_range.start
        };
        self.set_selection(anchor..offset, offset < anchor);
    }
    fn set_selection(&mut self, range: Range<usize>, reversed: bool) {
        let start = floor_char_boundary(&self.text, range.start);
        let end = floor_char_boundary(&self.text, range.end);
        self.selected_range = start.min(end)..start.max(end);
        self.selection_reversed = reversed && start != end;
    }
    fn replace_range(&mut self, range: Range<usize>, text: &str) -> Range<usize> {
        let start = floor_char_boundary(&self.text, range.start);
        let end = floor_char_boundary(&self.text, range.end).max(start);
        self.text.replace_range(start..end, text);
        let inserted_range = start..start + text.len();
        self.move_to(inserted_range.end);
        inserted_range
    }
    pub fn previous_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }
    pub fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }
    pub fn left(&mut self) {
        let index = if self.selected_range.is_empty() {
            self.previous_boundary(self.selected_range.start)
        } else {
            self.selected_range.start
        };
        self.move_to(index);
    }
    pub fn right(&mut self) {
        let index = if self.selected_range.is_empty() {
            self.next_boundary(self.selected_range.end)
        } else {
            self.selected_range.end
        };
        self.move_to(index);
    }
    pub fn backspace(&mut self) {
        if self.selected_range.is_empty() {
            self.selected_range.start = self.previous_boundary(self.selected_range.start);
        }
        self.remove_selection();
    }
    pub fn delete(&mut self) {
        if self.selected_range.is_empty() {
            self.selected_range.end = self.next_boundary(self.selected_range.end);
        }
        self.remove_selection();
    }
    fn remove_selection(&mut self) {
        self.replace_range(self.selection(), "");
    }
}

pub struct NoteEditor {
    mode: EditorMode,
    pub focus_handle: FocusHandle,
    edit: EditorText,
    marked_range: Option<Range<usize>>,
    last_layout: Option<(Vec<WrappedLine>, Vec<usize>)>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    vertical_x: Option<Pixels>,
    content_height: Pixels,
}
impl NoteEditor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self {
        Self::with_mode(text, EditorMode::Note, cx)
    }
    pub fn search(cx: &mut Context<Self>) -> Self {
        Self::with_mode(String::new(), EditorMode::Search, cx)
    }
    fn with_mode(text: String, mode: EditorMode, cx: &mut Context<Self>) -> Self {
        Self {
            mode,
            focus_handle: cx.focus_handle(),
            edit: EditorText::new(text),
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            vertical_x: None,
            content_height: px(NOTE_LINE_HEIGHT),
        }
    }
    pub fn text(&self) -> &str {
        self.edit.text()
    }
    pub fn content_height(&self) -> Pixels {
        self.content_height
    }
    pub fn newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }
    pub fn composing(&self) -> bool {
        self.marked_range.is_some()
    }
    fn vertical(
        &mut self,
        direction: VerticalDirection,
        selection: SelectionMode,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self.position_at(self.edit.cursor_offset()) else {
            return;
        };
        let desired_x = self.vertical_x.unwrap_or(position.x);
        let delta = if matches!(direction, VerticalDirection::Down) {
            px(NOTE_LINE_HEIGHT)
        } else {
            -px(NOTE_LINE_HEIGHT)
        };
        let target_y = position.y + delta;
        let index = if target_y < px(0.) {
            0
        } else if target_y >= self.content_height {
            self.edit.text().len()
        } else {
            self.index_at(point(desired_x, target_y + px(NOTE_LINE_HEIGHT / 2.)))
        };
        if matches!(selection, SelectionMode::Extend) {
            self.select_to(index, cx);
        } else {
            self.move_to(index, cx);
        }
        self.vertical_x = Some(desired_x);
    }
    fn word(&mut self, direction: WordDirection, cx: &mut Context<Self>) {
        let cursor = self.edit.cursor_offset();
        let index = if matches!(direction, WordDirection::Forward) {
            self.edit
                .text()
                .unicode_word_indices()
                .find_map(|(index, word)| {
                    (index + word.len() > cursor).then_some(index + word.len())
                })
                .unwrap_or(self.edit.text().len())
        } else {
            self.edit
                .text()
                .unicode_word_indices()
                .rev()
                .find_map(|(index, _)| (index < cursor).then_some(index))
                .unwrap_or(0)
        };
        self.move_to(index, cx);
    }
    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.left();
        self.vertical_x = None;
        cx.notify();
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.right();
        self.vertical_x = None;
        cx.notify();
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.edit.previous_boundary(self.edit.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.edit.next_boundary(self.edit.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.edit.text().len(), cx)
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.edit.cursor_offset();
        self.move_to(
            self.edit.text()[..cursor]
                .rfind('\n')
                .map_or(0, |index| index + 1),
            cx,
        );
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.edit.cursor_offset();
        let end = self.edit.text()[cursor..]
            .find('\n')
            .map_or(self.edit.text().len(), |index| cursor + index);
        self.move_to(end, cx);
    }
    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            self.replace_text_in_range(None, "", window, cx);
            return;
        }
        self.edit.backspace();
        self.last_layout = None;
        self.vertical_x = None;
        cx.notify();
    }
    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            self.replace_text_in_range(None, "", window, cx);
            return;
        }
        self.edit.delete();
        self.last_layout = None;
        self.vertical_x = None;
        cx.notify();
    }
    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            self.unmark_text(window, cx);
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn range_to_replace(&self, range_utf16: Option<&Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| utf16_range_to_byte(self.edit.text(), range))
            .or(self.marked_range.clone())
            .unwrap_or(self.edit.selection())
    }

    fn write_selection_to_clipboard(&self, cx: &mut App) -> bool {
        let selection = self.edit.selection();
        if selection.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(
            self.edit.text()[selection].to_owned(),
        ));
        true
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.write_selection_to_clipboard(cx);
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            self.unmark_text(window, cx);
        }
        if self.write_selection_to_clipboard(cx) {
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.edit.move_to(offset);
        self.vertical_x = None;
        cx.notify();
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else {
            return 0;
        };
        floor_char_boundary(self.edit.text(), self.index_at(position - bounds.origin))
    }
    fn index_at(&self, position: Point<Pixels>) -> usize {
        let Some((lines, starts)) = &self.last_layout else {
            return 0;
        };
        let mut top = px(0.);
        for (line, start) in lines.iter().zip(starts) {
            let height = line.size(px(NOTE_LINE_HEIGHT)).height;
            if position.y < top + height {
                let index = line
                    .closest_index_for_position(
                        point(position.x, (position.y - top).max(px(0.))),
                        px(NOTE_LINE_HEIGHT),
                    )
                    .unwrap_or_else(|index| index);
                return floor_char_boundary(self.edit.text(), start.saturating_add(index));
            }
            top += height;
        }
        self.edit.text().len()
    }
    fn position_at(&self, index: usize) -> Option<Point<Pixels>> {
        let index = floor_char_boundary(self.edit.text(), index);
        let (lines, starts) = self.last_layout.as_ref()?;
        let mut top = px(0.);
        for (line, start) in lines.iter().zip(starts) {
            if index <= start + line.len() {
                let mut position = wrapped_position(line, index.saturating_sub(*start))?;
                position.y += top;
                return Some(position);
            }
            top += line.size(px(NOTE_LINE_HEIGHT)).height;
        }
        None
    }
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.edit.select_to(offset);
        self.vertical_x = None;
        cx.notify();
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(VerticalDirection::Up, SelectionMode::Move, cx);
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(VerticalDirection::Down, SelectionMode::Move, cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(VerticalDirection::Up, SelectionMode::Extend, cx);
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(VerticalDirection::Down, SelectionMode::Extend, cx);
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.word(WordDirection::Backward, cx);
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.word(WordDirection::Forward, cx);
    }
}
impl EntityInputHandler for NoteEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = utf16_range_to_byte(self.edit.text(), &range_utf16);
        actual_range.replace(byte_range_to_utf16(self.edit.text(), &range));
        Some(self.edit.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: byte_range_to_utf16(self.edit.text(), &self.edit.selection()),
            reversed: self.edit.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| byte_range_to_utf16(self.edit.text(), range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_to_replace(range_utf16.as_ref());

        let new_text = self.mode.normalize_text(new_text);
        self.edit.replace_range(range, &new_text);
        self.last_layout = None;
        self.vertical_x = None;
        self.marked_range.take();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_to_replace(range_utf16.as_ref());

        let new_text = self.mode.normalize_text(new_text);
        let inserted = self.edit.replace_range(range, &new_text);
        self.last_layout = None;
        self.marked_range = (!new_text.is_empty()).then_some(inserted.clone());
        self.vertical_x = None;
        if let Some(selected) = new_selected_range_utf16 {
            let selected = utf16_range_to_byte(&new_text, &selected);
            self.edit.set_selection(
                inserted.start + selected.start..inserted.start + selected.end,
                false,
            );
        }

        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = utf16_range_to_byte(self.edit.text(), &range_utf16);
        let start = self.position_at(range.start)?;
        let end = self.position_at(range.end)?;
        if start.y != end.y {
            return Some(Bounds::new(
                point(bounds.left(), bounds.top() + start.y),
                size(bounds.size.width, end.y - start.y + px(NOTE_LINE_HEIGHT)),
            ));
        }
        Some(Bounds::new(
            bounds.origin + start,
            size(
                (end.x - start.x).max(px(NOTE_CARET_WIDTH)),
                px(NOTE_LINE_HEIGHT),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.last_bounds?.localize(&position)?;
        Some(byte_to_utf16(
            self.edit.text(),
            floor_char_boundary(self.edit.text(), self.index_for_mouse_position(position)),
        ))
    }
}

pub fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut utf16_count = 0;
    for (byte_offset, character) in text.char_indices() {
        if utf16_count + character.len_utf16() > offset {
            return floor_char_boundary(text, byte_offset);
        }
        utf16_count += character.len_utf16();
    }
    text.len()
}

fn byte_to_utf16(text: &str, offset: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    text[..offset].encode_utf16().count()
}

fn utf16_range_to_byte(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = utf16_to_byte(text, range.start);
    let end = utf16_to_byte(text, range.end);
    start.min(end)..start.max(end)
}

fn byte_range_to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end)
}
fn wrapped_position(line: &WrappedLine, index: usize) -> Option<Point<Pixels>> {
    for (row, boundary) in line.wrap_boundaries().iter().enumerate() {
        let glyph = &line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
        if glyph.index == index {
            return Some(point(px(0.), px(NOTE_LINE_HEIGHT) * (row + 1)));
        }
    }
    line.position_for_index(index, px(NOTE_LINE_HEIGHT))
}

fn caret_quad(
    line: &WrappedLine,
    start: usize,
    cursor: usize,
    origin: Point<Pixels>,
) -> Option<PaintQuad> {
    if cursor < start || cursor > start + line.len() {
        return None;
    }
    let position = wrapped_position(line, cursor - start)?;
    Some(fill(
        Bounds::new(
            origin + position,
            size(px(NOTE_CARET_WIDTH), px(NOTE_LINE_HEIGHT)),
        ),
        LAVENDER,
    ))
}

fn selection_quads(
    line: &WrappedLine,
    start: usize,
    selected: &Range<usize>,
    bounds: Bounds<Pixels>,
) -> Vec<PaintQuad> {
    if selected.is_empty() || selected.end <= start || selected.start > start + line.len() {
        return Vec::new();
    }
    let from = selected.start.saturating_sub(start).min(line.len());
    let to = selected.end.saturating_sub(start).min(line.len());
    let from_position = wrapped_position(line, from).unwrap_or_default();
    let to_position = wrapped_position(line, to).unwrap_or_default();
    let mut selection = Vec::new();
    let mut row_y = from_position.y;
    while row_y <= to_position.y {
        if row_y == to_position.y && to_position.x == px(0.) && row_y > from_position.y {
            break;
        }
        let left = if row_y == from_position.y {
            from_position.x
        } else {
            px(0.)
        };
        let right = if row_y == to_position.y {
            to_position.x
        } else {
            bounds.size.width
        };
        selection.push(fill(
            Bounds::new(
                point(bounds.left() + left, bounds.top() + row_y),
                size(
                    (right - left).max(px(NOTE_CARET_WIDTH)),
                    px(NOTE_LINE_HEIGHT),
                ),
            ),
            NOTE_SELECTION,
        ));
        row_y += px(NOTE_LINE_HEIGHT);
    }
    selection
}

struct EditorElement {
    editor: Entity<NoteEditor>,
}
struct EditorPaint {
    lines: Vec<WrappedLine>,
    starts: Vec<usize>,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
}
impl IntoElement for EditorElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
fn text_runs(editor: &NoteEditor) -> (SharedString, Vec<TextRun>) {
    let placeholder = editor.edit.text().is_empty();
    let text: SharedString = if placeholder {
        editor.mode.placeholder().into()
    } else {
        editor.edit.text().to_owned().into()
    };
    let color = if placeholder {
        FAINT
    } else {
        editor.mode.text_color()
    };
    let run = text_run(text.len(), font(FONT_UI), color);
    let runs = if let Some(marked) = &editor.marked_range {
        vec![
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.len(),
                underline: Some(UnderlineStyle {
                    color: Some(LAVENDER.into()),
                    thickness: px(NOTE_BORDER_WIDTH),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: text.len().saturating_sub(marked.end),
                ..run
            },
        ]
    } else {
        vec![run]
    };
    (text, runs)
}
fn shape(
    window: &Window,
    text: SharedString,
    runs: &[TextRun],
    width: Pixels,
    mode: EditorMode,
) -> Vec<WrappedLine> {
    let wrap_width = match mode {
        EditorMode::Note => Some(width.max(px(NOTE_CARET_WIDTH))),
        EditorMode::Search => None,
    };
    match window
        .text_system()
        .shape_text(text, px(mode.text_size()), runs, wrap_width, None)
    {
        Ok(lines) => lines.into_vec(),
        Err(error) => {
            eprintln!("Editor de notas: {error}");
            vec![WrappedLine::default()]
        }
    }
}
impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorPaint;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let editor = self.editor.read(cx);
        let mode = editor.mode;
        let (text, runs) = text_runs(editor);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(NOTE_MAX_WIDTH),
            });
            let lines = shape(window, text.clone(), &runs, width, mode);
            let height = lines
                .iter()
                .map(|line| line.size(px(NOTE_LINE_HEIGHT)).height)
                .fold(px(0.), |total, height| total + height);
            size(width, height.max(px(NOTE_LINE_HEIGHT)))
        });
        (layout, ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> EditorPaint {
        let editor = self.editor.read(cx);
        let (text, runs) = text_runs(editor);
        let lines = shape(window, text, &runs, bounds.size.width, editor.mode);
        let shaped_text_length =
            lines.iter().map(WrappedLine::len).sum::<usize>() + lines.len().saturating_sub(1);
        let cursor = editor.edit.cursor_offset().min(shaped_text_length);
        let mut starts = Vec::new();
        let mut start = 0;
        let mut top = bounds.top();
        let mut selection = Vec::new();
        let mut caret = None;
        for line in &lines {
            starts.push(start);
            let line_bounds = Bounds::new(point(bounds.left(), top), bounds.size);
            selection.extend(selection_quads(
                line,
                start,
                &editor.edit.selection(),
                line_bounds,
            ));
            if let Some(quad) = caret_quad(line, start, cursor, line_bounds.origin) {
                caret = Some(quad);
            }
            start += line.len() + 1;
            top += line.size(px(NOTE_LINE_HEIGHT)).height;
        }
        EditorPaint {
            lines,
            starts,
            selection,
            caret,
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut EditorPaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        for selection in state.selection.drain(..) {
            window.paint_quad(selection);
        }
        let mut origin = bounds.origin;
        for line in &state.lines {
            if let Err(error) = line.paint(
                origin,
                px(NOTE_LINE_HEIGHT),
                TextAlign::Left,
                None,
                window,
                cx,
            ) {
                eprintln!("Editor de notas: {error}");
            }
            origin.y += line.size(px(NOTE_LINE_HEIGHT)).height;
        }
        if focus.is_focused(window)
            && let Some(caret) = state.caret.take()
        {
            window.paint_quad(caret);
        }
        self.editor.update(cx, |editor, cx| {
            if editor.content_height != bounds.size.height {
                editor.content_height = bounds.size.height;
                cx.notify();
            }
            editor.last_layout = Some((
                std::mem::take(&mut state.lines),
                std::mem::take(&mut state.starts),
            ));
            editor.last_bounds = Some(bounds);
        });
    }
}
impl Render for NoteEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context(self.mode.key_context())
            .when(matches!(self.mode, EditorMode::Search), |field| {
                field.min_w(px(0.)).overflow_hidden()
            })
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(EditorElement {
                editor: cx.entity(),
            })
    }
}
impl Focusable for NoteEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
fn editing_key_bindings(context: Option<&str>) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("alt-left", WordLeft, context),
        KeyBinding::new("alt-right", WordRight, context),
        KeyBinding::new("cmd-left", Home, context),
        KeyBinding::new("cmd-right", End, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
    ]
}
pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some("NoteEditor");
    let mut bindings = editing_key_bindings(context);
    bindings.extend([
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("enter", SaveNote, context),
        KeyBinding::new("shift-enter", NewLine, context),
        KeyBinding::new("escape", CancelNote, context),
    ]);
    bindings
}
pub fn search_key_bindings() -> Vec<KeyBinding> {
    editing_key_bindings(Some("SearchField"))
}

#[cfg(test)]
mod tests {
    use super::{EditorMode, EditorText, byte_to_utf16, utf16_to_byte};

    #[test]
    fn search_editor_normalizes_newlines_without_changing_other_text() {
        for (input, expected) in [
            ("main", "main"),
            ("feat/añadir\nfix/👍", "feat/añadir fix/👍"),
            ("main\r\nmaster\rbranch", "main  master branch"),
            ("\n\r", "  "),
        ] {
            assert_eq!(EditorMode::Search.normalize_text(input), expected);
            assert_eq!(EditorMode::Note.normalize_text(input), input);
        }
    }

    #[test]
    fn editor_selection_and_replacement_snap_stale_offsets() {
        let mut editor = EditorText::new("añb".into());
        editor.move_to(2);
        assert_eq!(editor.selection(), 1..1);
        editor.select_to(usize::MAX);
        assert_eq!(editor.selection(), 1..4);
        editor.replace_range(2..usize::MAX, "👍🏽");
        assert_eq!(editor.text(), "a👍🏽");
        assert_eq!(editor.selection(), 9..9);
        editor.select_to(2);
        assert_eq!(editor.selection(), 1..9);
        editor.backspace();
        assert_eq!(editor.text(), "a");
        assert_eq!(editor.selection(), 1..1);
    }

    #[test]
    fn editor_utf16_offsets_stay_on_character_boundaries() {
        let text = "a👍b";
        for (utf16_offset, byte_offset) in [(0, 0), (1, 1), (2, 1), (3, 5), (4, 6), (99, 6)] {
            assert_eq!(utf16_to_byte(text, utf16_offset), byte_offset);
        }
        for (byte_offset, utf16_offset) in [(0, 0), (1, 1), (2, 1), (4, 1), (5, 3), (6, 4), (99, 4)]
        {
            assert_eq!(byte_to_utf16(text, byte_offset), utf16_offset);
        }
    }
}
