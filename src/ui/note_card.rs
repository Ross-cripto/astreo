use super::{controls::*, theme::*};
use crate::{
    app_state::AstreoView,
    notes::{
        Anchor, Note, NoteEvent, NoteState, SECONDS_PER_DAY, SECONDS_PER_HOUR, SECONDS_PER_MINUTE,
        anchor::{self, Resolved},
    },
};
use gpui::{prelude::*, *};

#[derive(Debug, PartialEq)]
enum BodyPart {
    Text { text: String, code: bool },
    NewLine,
}
fn body_parts(text: &str) -> Vec<BodyPart> {
    let mut parts = Vec::new();
    for (index, span) in text.split('`').enumerate() {
        for line in span.split_inclusive('\n') {
            let content = line.strip_suffix('\n').unwrap_or(line);
            for word in content.split_inclusive(char::is_whitespace) {
                parts.push(BodyPart::Text {
                    text: word.to_owned(),
                    code: index % 2 == 1,
                });
            }
            if line.ends_with('\n') {
                parts.push(BodyPart::NewLine);
            }
        }
    }
    parts
}
pub fn body(text: &str) -> Div {
    let mut element = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_0()
        .text_color(NOTE_INK);
    let mut line_start = true;
    for part in body_parts(text) {
        match part {
            BodyPart::NewLine => {
                element = element.child(div().w_full().h(if line_start {
                    px(NOTE_LINE_HEIGHT)
                } else {
                    px(0.)
                }));
                line_start = true;
            }
            BodyPart::Text { text, code } => {
                let mut run = text_run(
                    text.len(),
                    if code { code_font() } else { font(FONT_UI) },
                    NOTE_INK,
                );
                run.background_color = code.then_some(FILL_STRONG.into());
                element = element.child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .text_size(px(if code { CODE_META_SIZE } else { BODY_SIZE }))
                        .line_height(px(NOTE_LINE_HEIGHT))
                        .child(StyledText::new(text).with_runs(vec![run])),
                );
                line_start = false;
            }
        }
    }
    element
}

pub fn relative_time(created_at: u64, now: u64) -> String {
    let elapsed = now.saturating_sub(created_at);
    if elapsed < SECONDS_PER_MINUTE {
        return "ahora".into();
    }
    if elapsed < SECONDS_PER_HOUR {
        return format!("hace {} min", elapsed / SECONDS_PER_MINUTE);
    }
    if elapsed < SECONDS_PER_DAY {
        return format!("hace {} h", elapsed / SECONDS_PER_HOUR);
    }
    format!("hace {} d", elapsed / SECONDS_PER_DAY)
}
pub fn location(position: Resolved) -> String {
    match position {
        Resolved::File => "archivo".into(),
        Resolved::Line { number, .. } => format!("línea {number}"),
    }
}
pub fn changed_tag() -> Div {
    status_tag("la línea cambió", MODIFIED_FILL, MODIFIED)
}
pub fn peek(note: &Note, resolved: Resolved) -> Div {
    let mut element = div();
    if matches!(resolved, Resolved::Line { lost: true, .. })
        && let Anchor::Line { text, .. } = &note.anchor
    {
        element = element
            .mt(px(SPACE_MD))
            .p(px(SPACE_MD))
            .bg(CODE_PEEK_FILL)
            .border(px(HAIRLINE_WIDTH))
            .border_color(HAIRLINE)
            .rounded(px(RADIUS_CONTROL))
            .font(code_font())
            .text_size(px(NOTE_META_SIZE))
            .line_height(px(CODE_PEEK_HEIGHT))
            .text_color(CODE_PEEK_INK)
            .child(text.clone());
    }
    element
}
fn notch(edge_color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let left = bounds.bottom_left();
            let peak = point(bounds.left() + bounds.size.width / 2., bounds.top());
            let right = bounds.bottom_right();
            let mut fill = PathBuilder::fill();
            fill.move_to(left);
            fill.line_to(peak);
            fill.line_to(right);
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, NOTE_NOTCH_FILL);
            }
            let mut edge = PathBuilder::stroke(px(NOTE_BORDER_WIDTH));
            edge.move_to(left);
            edge.line_to(peak);
            edge.line_to(right);
            if let Ok(path) = edge.build() {
                window.paint_path(path, edge_color);
            }
        },
    )
    .absolute()
    .left(px(NOTE_NOTCH_LEFT))
    .top(px(NOTE_NOTCH_TOP))
    .w(px(NOTE_NOTCH_SIZE))
    .h(px(-NOTE_NOTCH_TOP + NOTE_BORDER_WIDTH))
}
pub fn note_actions(note: &Note, open_menu: Option<u64>, entity: Entity<AstreoView>) -> Div {
    let is_open = note.state == NoteState::Open;
    let id = note.id;
    let menu_entity = entity.clone();
    let more = icon_button(("note-more", id), "more")
        .when(open_menu == Some(id), |button| button.bg(FILL_STRONG))
        .on_click(move |event, _, app| {
            app.stop_propagation();
            menu_entity.update(app, |view, cx| {
                view.toggle_note_menu(id, event.position(), cx)
            });
        });
    let event_entity = entity.clone();
    let event = if is_open {
        NoteEvent::Resolve
    } else {
        NoteEvent::Reopen
    };
    let handler = move |_: &ClickEvent, _: &mut Window, app: &mut App| {
        app.stop_propagation();
        event_entity.update(app, |view, cx| view.apply_note_event(id, event, cx));
    };
    let primary = if is_open {
        icon_button(("note-check", id), "check")
            .on_click(handler)
            .into_any_element()
    } else {
        text_button(("note-reopen", id), "Reabrir")
            .h(px(SPACE_3XL))
            .on_click(handler)
            .into_any_element()
    };
    row()
        .gap(px(if is_open { SPACE_XXS } else { SPACE_MD }))
        .child(primary)
        .when(is_open, |element| {
            element.child(
                icon_button(("note-edit", id), "note").on_click(move |_, window, app| {
                    app.stop_propagation();
                    entity.update(app, |view, cx| view.edit_note(id, window, cx));
                }),
            )
        })
        .child(more)
}
pub fn ring(element: impl IntoElement, selected: bool) -> Div {
    let outset = px(NOTE_FOCUS_GAP + NOTE_FOCUS_WIDTH);
    div()
        .relative()
        .when(selected, |frame| {
            frame.child(
                div()
                    .absolute()
                    .top(-outset)
                    .bottom(-outset)
                    .left(-outset)
                    .right(-outset)
                    .rounded(px(RADIUS_CARD))
                    .border(px(NOTE_FOCUS_WIDTH))
                    .border_color(NOTE_FOCUS),
            )
        })
        .child(element)
}

pub fn render(view: &AstreoView, id: u64, entity: Entity<AstreoView>) -> Div {
    let Some(notes) = &view.notes else {
        return div();
    };
    let Some(note) = notes.store.notes().iter().find(|note| note.id == id) else {
        return div();
    };
    let lines = view
        .shown_file()
        .and_then(|file| file.text())
        .map_or(&[][..], |text| text.lines.as_slice());
    let resolved = anchor::resolve(&note.anchor, lines);
    let open_menu = notes.menu.as_ref().map(|menu| menu.id);
    let card = if note.state == NoteState::Resolved {
        resolved_strip(note, None, open_menu, entity)
    } else {
        open_note_card(
            note,
            resolved,
            notes.current == Some(id),
            &view.open_note_ids(),
            open_menu,
            entity,
        )
    };
    note_slot(ring(card, notes.current == Some(id)))
        .when(note.state == NoteState::Resolved, |slot| {
            slot.mt(px(NOTE_STRIP_MARGIN_TOP))
                .mb(px(NOTE_STRIP_MARGIN_BOTTOM))
        })
        .when(has_non_text_body(view), non_text_slot)
}

fn progress_label(open_ids: &[u64], id: u64) -> Option<String> {
    open_ids
        .iter()
        .position(|candidate| *candidate == id)
        .map(|index| format!("{} de {}", index + 1, open_ids.len()))
}

fn open_note_card(
    note: &Note,
    resolved: Resolved,
    selected: bool,
    open_ids: &[u64],
    open_menu: Option<u64>,
    entity: Entity<AstreoView>,
) -> Div {
    let progress = progress_label(open_ids, note.id);
    let header = row()
        .gap(px(SPACE_MD))
        .child(avatar())
        .child(author_label())
        .child(caption(format!(
            "{} · {}",
            relative_time(note.created_at, crate::notes::now()),
            location(resolved)
        )))
        .when(
            matches!(resolved, Resolved::Line { lost: true, .. }),
            |element| element.child(changed_tag()),
        )
        .child(div().flex_1())
        .when(selected, |element| {
            element.children(progress.map(|label| {
                div()
                    .text_size(px(CAPTION_SIZE))
                    .text_color(LAVENDER)
                    .child(label)
            }))
        })
        .child(note_actions(note, open_menu, entity));
    div()
        .relative()
        .bg(NOTE_FILL)
        .border(px(NOTE_BORDER_WIDTH))
        .border_color(NOTE_EDGE)
        .rounded(px(RADIUS_PANEL))
        .py(px(SPACE_MD))
        .pr(px(SPACE_MD))
        .child(notch(NOTE_EDGE))
        .child(div().pl(px(SPACE_LG)).child(header))
        .child(
            div()
                .pl(px(NOTE_BODY_INDENT))
                .pr(px(SPACE_MD))
                .pt(px(SPACE_MD))
                .child(body(&note.body))
                .child(peek(note, resolved)),
        )
        .child(footer().pl(px(NOTE_BODY_INDENT)).pt(px(SPACE_MD)))
}

fn author_label() -> Div {
    div()
        .text_size(px(LABEL_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(NOTE_INK)
        .child("Tú")
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(CAPTION_SIZE))
        .text_color(FAINT)
        .child(text.into())
}

fn note_slot(child: impl IntoElement) -> Div {
    div()
        .mt(px(SPACE_MD))
        .mr(px(SPACE_3XL))
        .mb(px(NOTE_MARGIN_BOTTOM))
        .ml(px(NOTE_MARGIN_LEFT))
        .max_w(px(NOTE_MAX_WIDTH))
        .child(child)
}

fn has_non_text_body(view: &AstreoView) -> bool {
    view.shown_file().is_some_and(|file| file.text().is_none())
}

fn non_text_slot(slot: Div) -> Div {
    slot.mt(px(NOTE_FILE_MARGIN_TOP))
        .mx(px(NOTE_FILE_MARGIN_SIDE))
        .mb(px(NOTE_FILE_MARGIN_BOTTOM))
}

pub fn resolved_strip(
    note: &Note,
    location: Option<Div>,
    open_menu: Option<u64>,
    entity: Entity<AstreoView>,
) -> Div {
    let on_page = location.is_some();
    row()
        .h(px(if on_page {
            NOTE_PAGE_STRIP_HEIGHT
        } else {
            NOTE_STRIP_HEIGHT
        }))
        .pl(px(SPACE_LG))
        .pr(px(SPACE_SM))
        .gap(px(SPACE_MD))
        .bg(NOTE_STRIP_FILL)
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .rounded(px(RADIUS_CONTROL))
        .text_size(px(CAPTION_SIZE))
        .child(icon("check").text_color(LAVENDER).size(px(ICON_SMALL)))
        .when(!on_page, |strip| {
            strip.child(div().flex_shrink_0().text_color(MUTED).child("Resuelta"))
        })
        .when_some(location, |strip, location| {
            strip.child(location.flex_shrink_0())
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(FAINT)
                .child(note.body.clone()),
        )
        .child(note_actions(note, open_menu, entity))
}

fn footer() -> Div {
    row()
        .text_size(px(NOTE_META_SIZE))
        .text_color(NOTE_FOOTER)
        .gap_0()
        .child("→ Para el agente · ")
        .child(div().font(code_font()).child(".astreo/review.md"))
}
pub fn composer(view: &AstreoView, entity: Entity<AstreoView>) -> Div {
    let Some(notes) = &view.notes else {
        return div();
    };
    let Some(composer) = &notes.composer else {
        return div();
    };
    let cancel_entity = entity.clone();
    let lines = view
        .shown_file()
        .and_then(|file| file.text())
        .map_or(&[][..], |text| text.lines.as_slice());
    let Some((_, anchor)) = composer.location(&notes.store) else {
        return div();
    };
    let position = anchor::resolve(anchor, lines);
    let header = row()
        .gap(px(SPACE_MD))
        .pt(px(SPACE_BASE))
        .pl(px(SPACE_LG))
        .pr(px(SPACE_LG))
        .child(avatar())
        .child(author_label())
        .child(caption(location(position)));
    let actions = row()
        .gap(px(SPACE_LG))
        .pt(px(SPACE_LG))
        .pr(px(NOTE_COMPOSER_FOOTER_RIGHT))
        .pb(px(NOTE_COMPOSER_FOOTER_BOTTOM))
        .pl(px(NOTE_BODY_INDENT))
        .child(footer())
        .child(div().flex_1())
        .child(
            row()
                .flex_shrink_0()
                .text_size(px(CAPTION_SIZE))
                .text_color(FAINT)
                .child(kbd("⇧↵"))
                .child("Nueva línea"),
        )
        .child(
            text_button("cancel-note", "Cancelar")
                .px(px(SPACE_SM))
                .child(kbd("Esc"))
                .on_click(move |_, window, app| {
                    cancel_entity.update(app, |view, cx| view.cancel_note(window, cx))
                }),
        )
        .child(
            button("Guardar", ButtonVariant::Primary, "save-note")
                .h(px(SECONDARY_BUTTON_HEIGHT))
                .pl(px(SECONDARY_PADDING_LEFT))
                .pr(px(TAG_PADDING_X))
                .gap(px(SPACE_MD))
                .child(primary_kbd("↵"))
                .on_click(move |_, window, app| {
                    entity.update(app, |view, cx| view.save_note(window, cx))
                }),
        );
    note_slot(
        div()
            .relative()
            .child(
                div()
                    .absolute()
                    .top(-px(NOTE_EDITOR_GLOW_WIDTH))
                    .bottom(-px(NOTE_EDITOR_GLOW_WIDTH))
                    .left(-px(NOTE_EDITOR_GLOW_WIDTH))
                    .right(-px(NOTE_EDITOR_GLOW_WIDTH))
                    .rounded(px(RADIUS_PANEL + NOTE_EDITOR_GLOW_WIDTH))
                    .border(px(NOTE_EDITOR_GLOW_WIDTH))
                    .border_color(NOTE_EDITOR_GLOW),
            )
            .child(
                div()
                    .relative()
                    .bg(NOTE_FILL)
                    .border(px(NOTE_BORDER_WIDTH))
                    .border_color(NOTE_EDITOR_EDGE)
                    .rounded(px(RADIUS_PANEL))
                    .child(notch(NOTE_EDITOR_EDGE))
                    .child(header)
                    .child(
                        div()
                            .pl(px(NOTE_BODY_INDENT))
                            .pr(px(CARD_GAP))
                            .pt(px(SPACE_SM))
                            .child(composer.editor.clone()),
                    )
                    .child(actions),
            ),
    )
    .when(has_non_text_body(view), non_text_slot)
}

pub fn menu(view: &AstreoView, cx: &mut Context<AstreoView>) -> AnyElement {
    let Some(notes) = &view.notes else {
        return div().into_any_element();
    };
    let Some(menu_state) = &notes.menu else {
        return div().into_any_element();
    };
    let id = menu_state.id;
    let menu = div()
        .id("note-menu")
        .w(px(NOTES_MENU_WIDTH))
        .p(px(NOTES_MENU_PADDING))
        .bg(POPOVER)
        .shadow(vec![MENU_SHADOW])
        .rounded(px(RADIUS_WINDOW))
        .border(px(HAIRLINE_WIDTH))
        .border_color(WINDOW_EDGE)
        .on_mouse_down_out(cx.listener(|view, _, _, cx| {
            if let Some(notes) = &mut view.notes {
                notes.menu = None;
            }
            cx.notify();
        }))
        .child(
            menu_item("copy-note", "Copiar nota")
                .on_click(cx.listener(move |view, _, _, cx| view.copy_note(id, cx))),
        )
        .child(menu_item("delete-note", "Borrar nota").on_click(
            cx.listener(move |view, _, _, cx| view.apply_note_event(id, NoteEvent::Delete, cx)),
        ));
    deferred(anchored().position(menu_state.position).child(menu)).into_any_element()
}

fn menu_item(id: &'static str, label: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .h(px(BUTTON_HEIGHT))
        .px(px(NOTES_MENU_ITEM_PADDING_X))
        .rounded(px(RADIUS_CONTROL))
        .text_color(INK)
        .text_size(px(BODY_SIZE))
        .cursor_pointer()
        .hover(|style| style.bg(MENU_HIGHLIGHT))
        .active(|style| style.bg(FILL_PRESSED))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::{BodyPart, body_parts, relative_time};
    #[test]
    fn notes_body_preserves_newlines_and_styles_code_spans() {
        assert_eq!(
            body_parts("Usa `a b`\nahora"),
            vec![
                BodyPart::Text {
                    text: "Usa ".into(),
                    code: false
                },
                BodyPart::Text {
                    text: "a ".into(),
                    code: true
                },
                BodyPart::Text {
                    text: "b".into(),
                    code: true
                },
                BodyPart::NewLine,
                BodyPart::Text {
                    text: "ahora".into(),
                    code: false
                },
            ]
        );
    }
    #[test]
    fn notes_relative_time_uses_the_approved_boundaries() {
        for (elapsed, label) in [
            (0, "ahora"),
            (59, "ahora"),
            (60, "hace 1 min"),
            (3599, "hace 59 min"),
            (3600, "hace 1 h"),
            (86399, "hace 23 h"),
            (86400, "hace 1 d"),
        ] {
            assert_eq!(relative_time(100, 100 + elapsed), label);
        }
    }
}
