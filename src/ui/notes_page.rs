use super::{controls::*, note_card, theme::*};
use crate::{
    app_state::{AstreoView, NotesPage},
    notes::{
        Note, NoteState,
        anchor::{self, Resolved},
    },
    review::model::ReviewSet,
    utils::display_name,
};
use gpui::{prelude::*, *};

const PAGE_TITLE_ITEMS: usize = 1;
const PAGE_SECTION_ITEMS: usize = 1;

pub struct PageLayout {
    pub open_heading: Option<usize>,
    pub resolved_heading: Option<usize>,
    pub actions: Option<usize>,
    open_count: usize,
}
impl PageLayout {
    pub fn note_item(&self, note_index: usize) -> usize {
        let open_heading = usize::from(self.open_heading.is_some()) * PAGE_SECTION_ITEMS;
        let resolved_heading = if note_index >= self.open_count {
            usize::from(self.resolved_heading.is_some()) * PAGE_SECTION_ITEMS
        } else {
            0
        };
        PAGE_TITLE_ITEMS + open_heading + resolved_heading + note_index
    }
}

pub fn page_layout(open: usize, resolved: usize, has_actions: bool) -> PageLayout {
    let open_heading = (open > 0).then_some(PAGE_TITLE_ITEMS);
    let open_section_items = usize::from(open > 0) * PAGE_SECTION_ITEMS;
    let resolved_heading = (resolved > 0).then_some(PAGE_TITLE_ITEMS + open_section_items + open);
    let resolved_section_items = usize::from(resolved > 0) * PAGE_SECTION_ITEMS;
    let action_start =
        PAGE_TITLE_ITEMS + open_section_items + open + resolved_section_items + resolved;
    PageLayout {
        open_heading,
        resolved_heading,
        actions: has_actions.then_some(action_start),
        open_count: open,
    }
}

fn count_label(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn pill(empty: bool) -> Div {
    let mut pill = row()
        .px(px(SPACE_LG))
        .h(px(FILE_ROW_HEIGHT))
        .bg(FLOAT)
        .rounded(px(RADIUS_PILL))
        .text_size(px(CAPTION_SIZE))
        .text_color(INK_ROW);
    if !empty {
        pill = pill
            .child(kbd("↑↓"))
            .child("Elegir")
            .child("·")
            .child(kbd("↵"))
            .child("Abrir en el código")
            .child("·");
    }
    pill.child(kbd("Esc"))
        .child(if empty { "Volver al código" } else { "Volver" })
}

fn empty_state() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(EMPTY_NOTES_GAP))
        .child(icon("notes").size(px(EMPTY_NOTES_GLYPH)).text_color(FAINT))
        .child(
            div()
                .text_size(px(TITLE_LG_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK)
                .child("Sin notas todavía"),
        )
        .child(
            div()
                .max_w(px(NOTES_EMPTY_WIDTH))
                .text_center()
                .text_size(px(BODY_SIZE))
                .line_height(relative(BODY_LINE_HEIGHT))
                .text_color(MUTED)
                .child("Pulsa N para dejar una nota en la sección donde estás, o haz clic en el número de una línea. Aquí aparecerán todas, listas para el agente."),
        )
}

fn heading(open: usize, resolved: usize) -> Div {
    let open_label = if open == 0 {
        "Ninguna abierta".into()
    } else {
        count_label(open, "abierta", "abiertas")
    };
    let prefix = "Notas para el agente.";
    let suffix = format!(
        " {open_label}, {}.",
        count_label(resolved, "resuelta", "resueltas")
    );
    let mut heading_font = font(FONT_UI);
    heading_font.weight = FontWeight::SEMIBOLD;
    let runs = vec![
        text_run(prefix.len(), heading_font.clone(), INK),
        text_run(suffix.len(), heading_font, INK_DIM),
    ];
    div()
        .text_size(px(DISPLAY_SIZE))
        .line_height(relative(DISPLAY_LINE_HEIGHT))
        .child(StyledText::new(format!("{prefix}{suffix}")).with_runs(runs))
}

fn actions_row(page: &NotesPage, cx: &mut Context<AstreoView>) -> Div {
    row()
        .mt(px(SPACE_4XL))
        .gap(px(CARD_GAP))
        .child(
            button(
                if page.copied {
                    "Copiado"
                } else {
                    "Copiar como prompt"
                },
                ButtonVariant::Primary,
                "copy-prompt",
            )
            .h(px(BUTTON_LARGE_HEIGHT))
            .when(page.copied, |element| {
                element.child(icon("check").text_color(ON_LAVENDER))
            })
            .child(primary_kbd("⌘C"))
            .on_click(cx.listener(|view, _, _, cx| view.copy_prompt(cx))),
        )
        .child(
            text_button("save-notes-md", "Guardar .md")
                .h(px(BUTTON_LARGE_HEIGHT))
                .on_click(cx.listener(|view, _, _, cx| view.save_notes_markdown(cx))),
        )
}

fn note_meta(path: String, position: Resolved, detached: bool, color: Rgba) -> Div {
    row()
        .min_w_0()
        .child(
            div()
                .min_w_0()
                .truncate()
                .font(code_font())
                .text_size(px(NOTE_META_SIZE))
                .text_color(color)
                .child(format!("{path} · {}", note_card::location(position))),
        )
        .when(
            matches!(position, Resolved::Line { lost: true, .. }),
            |element| element.child(note_card::changed_tag()),
        )
        .when(detached, |element| {
            element.child(status_tag("ya sin cambios", FILL, FAINT))
        })
}

fn entry_fills(state: NoteState) -> (Rgba, Rgba) {
    match state {
        NoteState::Open => (NOTE_FILL_HOVER, NOTE_FILL_PRESSED),
        NoteState::Resolved => (FILL_SUBTLE, FILL),
    }
}

fn note_entry(
    note: &Note,
    selected: Option<u64>,
    review: &ReviewSet,
    latest: &ReviewSet,
    open_menu: Option<u64>,
    cx: &mut Context<AstreoView>,
) -> Stateful<Div> {
    let clickable = review.files.iter().any(|file| file.path == note.path);
    let current_file = latest.files.iter().find(|file| file.path == note.path);
    let position = if let Some(file) = current_file {
        let lines = file.text().map_or(&[][..], |text| text.lines.as_slice());
        anchor::resolve(&note.anchor, lines)
    } else {
        anchor::resolve_detached(&note.anchor)
    };
    let content = if note.state == NoteState::Open {
        div()
            .rounded(px(RADIUS_PANEL))
            .border(px(NOTE_BORDER_WIDTH))
            .border_color(NOTE_EDGE)
            .bg(NOTE_FILL)
            .pt(px(NOTES_PAGE_CARD_PADDING_TOP))
            .pb(px(NOTES_PAGE_CARD_PADDING_BOTTOM))
            .px(px(NOTES_PAGE_CARD_PADDING_X))
            .child(note_meta(
                note.path.display().to_string(),
                position,
                current_file.is_none(),
                MUTED,
            ))
            .child(
                div()
                    .pt(px(SPACE_XS))
                    .child(note_card::body(&note.body))
                    .child(note_card::peek(note, position)),
            )
    } else {
        note_card::resolved_strip(
            note,
            Some(note_meta(
                display_name(&note.path),
                position,
                current_file.is_none(),
                FAINT,
            )),
            open_menu,
            cx.entity(),
        )
    };
    let (hover_fill, pressed_fill) = entry_fills(note.state);
    let content = content
        .id(("page-note-surface", note.id))
        .when(clickable, |card| {
            card.hover(|style| style.bg(hover_fill))
                .active(|style| style.bg(pressed_fill))
        });
    let id = note.id;
    note_card::ring(content, selected == Some(id))
        .mb(px(SPACE_MD))
        .id(("page-note", id))
        .when(clickable, |element| {
            element.cursor_pointer().on_click(
                cx.listener(move |view, _, window, cx| view.open_note_in_code(id, window, cx)),
            )
        })
}

fn section_heading(state: NoteState) -> Div {
    let (top, label) = match state {
        NoteState::Open => (NOTES_PAGE_HEADING_TOP, "Abiertas"),
        NoteState::Resolved => (NOTES_PAGE_RESOLVED_HEADING_TOP, "Resueltas"),
    };
    div()
        .mt(px(top))
        .mb(px(SPACE_BASE))
        .text_size(px(BODY_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(MUTED)
        .child(label)
}

fn destination() -> Div {
    let prefix = "Siempre al día en ";
    let path = ".astreo/review.md";
    let suffix = ", dentro del worktree, para que el agente las lea.";
    let runs = vec![
        text_run(prefix.len(), font(FONT_UI), FAINT),
        text_run(path.len(), code_font(), MUTED),
        text_run(suffix.len(), font(FONT_UI), FAINT),
    ];
    div()
        .mt(px(CARD_GAP))
        .text_size(px(CAPTION_SIZE))
        .child(StyledText::new(format!("{prefix}{path}{suffix}")).with_runs(runs))
}

fn notes_column(
    all: &[Note],
    page: &NotesPage,
    review: &ReviewSet,
    latest: &ReviewSet,
    open_menu: Option<u64>,
    cx: &mut Context<AstreoView>,
) -> Div {
    if all.is_empty() {
        empty_state()
    } else {
        let open = all
            .iter()
            .filter(|note| note.state == NoteState::Open)
            .count();
        let resolved = all.len() - open;
        let layout = page_layout(open, resolved, open > 0);
        let mut column = div()
            .id("notes-page-scroll")
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .w_full()
            .max_w(px(NOTES_PAGE_MAX_WIDTH))
            .pt(px(NOTES_PAGE_TOP))
            .pb(px(FOOTER_HEIGHT))
            .px(px(NOTES_PAGE_PADDING_X))
            .child(heading(open, resolved));
        let mut previous_state = None;
        for note in all {
            if previous_state != Some(note.state) {
                column = column.child(section_heading(note.state));
                previous_state = Some(note.state);
            }
            column = column.child(note_entry(
                note,
                page.selected,
                review,
                latest,
                open_menu,
                cx,
            ));
        }
        if layout.actions.is_some() {
            column = column.child(actions_row(page, cx));
        }
        column = column.child(destination());
        div()
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .child(column)
    }
}

fn pill_overlay(empty: bool) -> Div {
    div()
        .absolute()
        .bottom(px(PILL_BOTTOM))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill(empty))
}

pub fn render(view: &AstreoView, cx: &mut Context<AstreoView>) -> Div {
    let Some(page) = view.notes.as_ref().and_then(|notes| notes.page.as_ref()) else {
        return div();
    };
    let Some(review) = view.review() else {
        return div();
    };
    let latest = view
        .live
        .as_ref()
        .map(|live| &live.review)
        .unwrap_or(&review);
    let all = view.page_notes();
    let empty = all.is_empty();
    let open_menu = view
        .notes
        .as_ref()
        .and_then(|notes| notes.menu.as_ref())
        .map(|menu| menu.id);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .mr(px(SPACE_MD))
        .mb(px(SPACE_MD))
        .bg(PANE)
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .rounded(px(RADIUS_PANEL))
        .overflow_hidden()
        .key_context("NotesPage")
        .track_focus(&page.focus)
        .child(notes_column(&all, page, &review, latest, open_menu, cx))
        .child(pill_overlay(empty))
}
