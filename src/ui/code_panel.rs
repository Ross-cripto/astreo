use super::{
    controls::*,
    ghost_rows,
    glass::{Glass, glass, reduce_transparency},
    theme::*,
};
use crate::{
    app_state::AstreoView,
    review::live::PillContent,
    review::{
        model::{FileBody, ReviewSet, Row},
        sections::Section,
    },
    utils::{display_name, too_long_label, unchanged_lines_label},
    workspace::status::ChangeKind,
};
use gpui::{prelude::*, *};

fn hairline_fill() -> Div {
    div()
        .flex_1()
        .min_w(px(SPACE_LG))
        .h(px(HAIRLINE_WIDTH))
        .bg(HAIRLINE)
}

fn section_header_row(section: &Section) -> Div {
    row()
        .w_full()
        .min_w_0()
        .relative()
        .h(px(SECTION_HEIGHT))
        .pl(px(CODE_INSET))
        .pr_0()
        .gap(px(SPACE_XL))
        .child(
            dot(section.is_new)
                .absolute()
                .left(px(SECTION_DOT_LEFT))
                .top(px(SECTION_DOT_TOP)),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(FONT_CODE)
                .text_size(px(CODE_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK_BRIGHT)
                .child(section.title.clone()),
        )
        .when(!section.caption.is_empty(), |element| {
            element.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(CAPTION_SIZE))
                    .text_color(FAINT)
                    .child(section.caption.clone()),
            )
        })
        .child(hairline_fill())
}

fn fold_row(range: &std::ops::Range<usize>, entity: Entity<AstreoView>) -> Stateful<Div> {
    let start = range.start;
    row()
        .id(("fold", start))
        .w_full()
        .h(px(SECTION_HEIGHT))
        .pl(px(CODE_INSET))
        .pr(px(SPACE_3XL))
        .gap(px(SPACE_LG))
        .text_size(px(CAPTION_SIZE))
        .text_color(FAINT)
        .cursor_pointer()
        .hover(|element| element.text_color(INK))
        .child(
            div()
                .flex_shrink_0()
                .child(unchanged_lines_label(range.len())),
        )
        .child(hairline_fill())
        .on_click(move |_, _, app| entity.update(app, |view, cx| view.expand_fold(start, cx)))
}

fn file_footer_row(review: &ReviewSet, file_index: usize) -> Div {
    let Some(file) = review.files.get(file_index) else {
        return div();
    };
    let mut footer = row()
        .w_full()
        .min_w_0()
        .h(px(TITLEBAR_HEIGHT))
        .px(px(SPACE_LG))
        .rounded(px(RADIUS_PANEL))
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .text_size(px(CAPTION_SIZE))
        .text_color(FAINT)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(format!("Fin de {}", display_name(&file.path))),
        )
        .child(div().flex_1());
    if let Some(next) = review.files.get(file_index + 1) {
        footer = footer
            .child(div().flex_shrink_0().child("Siguiente"))
            .child(icon("file"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(INK)
                    .child(display_name(&next.path)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(FONT_CODE)
                    .text_size(px(MICRO_SIZE))
                    .child(
                        next.text()
                            .and_then(|text| text.sections.first())
                            .map(|section| section.title.clone())
                            .unwrap_or_default(),
                    ),
            )
            .child(kbd("Espacio").flex_shrink_0());
    }
    div()
        .w_full()
        .h(px(FOOTER_HEIGHT))
        .pl(px(TITLEBAR_HEIGHT))
        .pr(px(SPACE_3XL))
        .pt(px(SPACE_3XL))
        .child(footer)
}

fn placeholder(body: &FileBody) -> Div {
    let label = match body {
        FileBody::Binary => "Archivo binario".to_owned(),
        FileBody::TooLarge { bytes } => {
            format!("Archivo demasiado grande · {}", file_size_label(*bytes))
        }
        FileBody::TooLong { lines } => too_long_label(*lines),
        FileBody::Special => "Archivo especial".to_owned(),
        FileBody::Unreadable { reason } => format!("No se pudo leer: {reason}"),
        FileBody::Text(_) => return div(),
    };
    div()
        .w_full()
        .pl(px(CODE_INSET))
        .py(px(SPACE_4XL))
        .text_color(MUTED)
        .child(label)
}

pub fn file_size_label(bytes: u64) -> String {
    const BYTES_PER_MB: u64 = 1024 * 1024;
    const BYTES_PER_GB: u64 = 1024 * BYTES_PER_MB;
    if bytes >= BYTES_PER_GB {
        return format!("{:.1} GB", bytes as f64 / BYTES_PER_GB as f64).replace('.', ",");
    }
    format!("{} MB", (bytes as f64 / BYTES_PER_MB as f64).round() as u64)
}

fn maximum_horizontal_offset(columns: usize, code_advance: Pixels, window: &Window) -> Pixels {
    let text_width = (window.viewport_size().width
        - px(SIDEBAR_WIDTH + SPACE_MD + 4. * HAIRLINE_WIDTH + CODE_INSET))
    .max(px(0.));
    let longest_width = code_advance * columns as f32;
    (longest_width - text_width).max(px(0.))
}

pub fn render(view: &AstreoView, window: &Window, cx: &mut Context<AstreoView>) -> Div {
    let Some(review) = view.review_arc() else {
        return div();
    };
    let Some(file) = view.shown_file() else {
        return div();
    };
    let file_label = match &file.status {
        ChangeKind::Renamed { from } => format!("{} → {}", from.display(), file.path.display()),
        _ => display_name(&file.path),
    };
    let no_colors_reason = file.text().and_then(|text| {
        text.no_colors_reason.map(|reason| {
            let caption = reason.caption();
            if text.sections_by_changes {
                return format!("{caption} · secciones por cambios");
            }
            caption.to_owned()
        })
    });
    let state = view.live.as_ref().map(|live| live.shown_state(&file.path));
    let is_seen = state.is_some_and(|state| state.is_seen());
    let is_changed = state.is_some_and(|state| state.is_changed());
    let departed = view.is_departed(&file.path);
    let caption = if departed {
        Some("Ya sin cambios sin commitear")
    } else if is_changed && view.missing_seen_snapshot(file) {
        Some("Sin copia de lo que viste")
    } else if is_changed && view.since_seen {
        Some("Cambió desde que lo viste · solo lo nuevo")
    } else if is_changed {
        Some("Cambió desde que lo viste")
    } else {
        None
    };
    let header = row()
        .h(px(PANEL_HEADER_HEIGHT))
        .flex_shrink_0()
        .min_w_0()
        .pl(px(SPACE_2XL))
        .pr(px(SPACE_XL))
        .gap(px(SPACE_LG))
        .border_b(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .child(icon("file"))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(file_label),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(FONT_CODE)
                .text_color(FAINT)
                .child(
                    file.path
                        .parent()
                        .unwrap_or_else(|| std::path::Path::new(""))
                        .to_string_lossy()
                        .into_owned(),
                ),
        )
        .when(!view.also_in(&file.path).is_empty(), |element| {
            let siblings = view.also_in(&file.path);
            let label = if siblings.len() == 1 {
                format!("También en {}", siblings[0].branch)
            } else {
                format!("También en {} worktrees", siblings.len())
            };
            let path = file.path.clone();
            element.child(
                row()
                    .id("also-in-worktree")
                    .h(px(ALSO_IN_CHIP_HEIGHT))
                    .max_w(px(ALSO_IN_CHIP_MAX_WIDTH))
                    .min_w_0()
                    .px(px(SPACE_MD))
                    .rounded(px(RADIUS_MD))
                    .bg(FILL_SUBTLE)
                    .text_size(px(CAPTION_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(MUTED)
                    .cursor_pointer()
                    .flex_shrink_0()
                    .hover(|style| style.bg(FILL_STRONG))
                    .active(|style| style.bg(FILL_PRESSED))
                    .child(icon("branch").size(px(STATUS_ICON_SIZE)).flex_shrink_0())
                    .child(div().min_w_0().truncate().child(label))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.compare_also_in(&path, window, cx)
                    })),
            )
        })
        .when(is_changed && !departed, |element| {
            element.child(changed_tag())
        })
        .when_some(caption, |element, caption| {
            element.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(CAPTION_SIZE))
                    .text_color(MUTED)
                    .child(caption),
            )
        })
        .when(view.previous, |element| {
            element.child(
                div()
                    .flex_shrink_0()
                    .text_color(REMOVED_INK)
                    .child("Versión anterior"),
            )
        })
        .when_some(no_colors_reason, |element, reason| {
            element.child(
                div()
                    .flex_shrink_0()
                    .text_color(FAINT)
                    .text_size(px(CAPTION_SIZE))
                    .child(reason),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .flex_shrink_0()
                .font(tabular_font(FONT_UI))
                .text_color(FAINT)
                .text_size(px(CAPTION_SIZE))
                .when(!departed, |element| {
                    element.child(format!(
                        "{} de {}",
                        view.live.as_ref().map_or(view.current_file + 1, |live| live
                            .entries
                            .iter()
                            .take(view.current_file + 1)
                            .filter(|entry| !entry.departed)
                            .count()),
                        view.live
                            .as_ref()
                            .map_or(review.files.len(), |live| live.present_count())
                    ))
                }),
        )
        .when(view.can_toggle_since_seen() && !departed, |element| {
            element.child(
                button(
                    if view.since_seen {
                        "Ver todo"
                    } else {
                        "Solo lo nuevo"
                    },
                    ButtonVariant::Secondary,
                    "toggle-since-seen",
                )
                .min_w(px(SINCE_TOGGLE_MIN_WIDTH))
                .child(kbd("T"))
                .on_click(cx.listener(|view, _, _, cx| view.toggle_since_seen(cx))),
            )
        })
        .child(if departed {
            disabled_button("Marcar visto")
                .child(kbd("V"))
                .into_any_element()
        } else {
            button(
                if is_seen {
                    "Quitar visto"
                } else {
                    "Marcar visto"
                },
                ButtonVariant::Secondary,
                "mark-seen",
            )
            .child(kbd("V"))
            .on_click(cx.listener(|view, _, _, cx| view.mark_seen(cx)))
            .into_any_element()
        });
    let body = if view.loading_since_seen() {
        div()
            .pl(px(CODE_INSET))
            .py(px(SPACE_4XL))
            .text_color(MUTED)
            .child("Leyendo solo lo nuevo…")
            .into_any_element()
    } else if let Some(text) = file.text() {
        let rows = view.rows.clone();
        let file_index = view.current_file;
        let maximum =
            maximum_horizontal_offset(text.longest_line_columns, view.code_advance, window);
        let offset = view.horizontal_offset.clamp(px(0.), maximum);
        let entity = cx.entity();
        let rendered_file = file.clone();
        list(view.list.clone(), move |index, window, app| {
            let Some(text) = rendered_file.text() else {
                return div().into_any_element();
            };
            match rows.get(index) {
                Some(Row::Note(id)) => {
                    super::note_card::render(entity.read(app), *id, entity.clone())
                        .into_any_element()
                }
                Some(Row::Composer) => {
                    super::note_card::composer(entity.read(app), entity.clone()).into_any_element()
                }
                Some(Row::SectionHeader(index)) => text
                    .sections
                    .get(*index)
                    .map(section_header_row)
                    .unwrap_or_else(div)
                    .into_any_element(),
                Some(Row::Line(index)) => text
                    .lines
                    .get(*index)
                    .map(|line| ghost_rows::notable_line(line, *index, offset, entity.clone()))
                    .unwrap_or_else(div)
                    .into_any_element(),
                Some(Row::OldLine(index)) => text
                    .old_lines
                    .get(*index)
                    .map(|line| ghost_rows::old_line(line, offset))
                    .unwrap_or_else(div)
                    .into_any_element(),
                Some(Row::Ghost(index)) => text
                    .old_lines
                    .get(*index)
                    .map(|line| ghost_rows::ghost(line, offset, window))
                    .unwrap_or_else(div)
                    .into_any_element(),
                Some(Row::GhostFragment(index)) => text
                    .lines
                    .get(*index)
                    .map(|line| ghost_rows::fragment(line, offset, window))
                    .unwrap_or_else(div)
                    .into_any_element(),
                Some(Row::Fold { range }) if range.end <= text.lines.len() => {
                    fold_row(range, entity.clone()).into_any_element()
                }
                Some(Row::FileFooter) => file_footer_row(&review, file_index).into_any_element(),
                _ => div().into_any_element(),
            }
        })
        .flex_1()
        .min_h_0()
        .pb(px(FOOTER_HEIGHT))
        .into_any_element()
    } else {
        let mut body = div().id("non-text-notes").flex_1().overflow_y_scroll();
        for row in view.rows.iter() {
            body = match row {
                Row::Note(id) => body.child(super::note_card::render(view, *id, cx.entity())),
                Row::Composer => body.child(super::note_card::composer(view, cx.entity())),
                _ => body,
            };
        }
        body.child(placeholder(&file.body)).into_any_element()
    };
    let pill = bottom_pill(view, cx);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .mr(px(SPACE_MD))
        .mb(px(SPACE_MD))
        .rounded(px(RADIUS_PANEL))
        .bg(PANE)
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .child(
            div()
                .id("code-body")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, window, cx| {
                    let delta = event.delta.pixel_delta(px(CODE_HEIGHT)).x;
                    if delta == px(0.) {
                        return;
                    }
                    let Some(file) = view.shown_file() else {
                        return;
                    };
                    let Some(text) = file.text() else {
                        return;
                    };
                    let maximum = maximum_horizontal_offset(
                        text.longest_line_columns,
                        view.code_advance,
                        window,
                    );
                    view.horizontal_offset =
                        (view.horizontal_offset - delta).clamp(px(0.), maximum);
                    cx.notify();
                }))
                .child(body),
        )
        .child(
            div()
                .absolute()
                .bottom(px(PILL_BOTTOM))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(deferred(pill)),
        )
}

fn live_pill(content: &PillContent, cx: &mut Context<AstreoView>) -> Stateful<Div> {
    let copy = row()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .gap_0()
        .text_size(px(CAPTION_SIZE))
        .text_color(INK_ROW)
        .children(content.text_parts().into_iter().map(|part| {
            div()
                .whitespace_nowrap()
                .when(!part.filename, |element| element.flex_shrink_0())
                .when(part.filename, |element| {
                    element
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(INK)
                })
                .child(part.text)
        }));
    glass(row(), Glass::LivePill, reduce_transparency())
        .id("live-pill")
        .h(px(LIVE_PILL_HEIGHT))
        .max_w_full()
        .cursor_pointer()
        .hover(|element| {
            element.bg(if reduce_transparency() {
                LIVE_PILL_HOVER_OPAQUE
            } else {
                LIVE_PILL_HOVER
            })
        })
        .active(|element| {
            element.bg(if reduce_transparency() {
                LIVE_PILL_ACTIVE_OPAQUE
            } else {
                LIVE_PILL_ACTIVE
            })
        })
        .child(copy)
        .child(
            button("Ver lo nuevo", ButtonVariant::Secondary, "show-new")
                .flex_shrink_0()
                .h(px(LIVE_BUTTON_HEIGHT))
                .child(kbd("⌘J")),
        )
        .on_click(cx.listener(|view, _, _, cx| view.show_new(cx)))
}

fn bottom_pill(view: &AstreoView, cx: &mut Context<AstreoView>) -> AnyElement {
    let content = view.live.as_ref().and_then(|live| live.pill.as_ref());
    if let Some(content) = content {
        if reduce_motion() {
            return live_pill(content, cx).into_any_element();
        }
        return live_pill(content, cx)
            .relative()
            .with_animation(
                ("pill-enter", view.pill_epoch),
                Animation::new(std::time::Duration::from_millis(PILL_ENTER_MS))
                    .with_easing(ease_out_quint()),
                move |pill, progress| pill.opacity(progress).top(px(PILL_RISE * (1. - progress))),
            )
            .into_any_element();
    }
    if !reduce_motion()
        && let Some(content) = &view.pill_outgoing
    {
        return live_pill(content, cx)
            .with_animation(
                ("pill-exit", view.pill_epoch),
                Animation::new(std::time::Duration::from_millis(PILL_EXIT_MS)),
                |pill, progress| pill.opacity(1. - progress),
            )
            .into_any_element();
    }
    glass(
        row().gap(px(SPACE_SM)),
        Glass::ShortcutPill,
        reduce_transparency(),
    )
    .text_size(px(CAPTION_SIZE))
    .text_color(INK_ROW)
    .child(kbd("⌥"))
    .child("Mantén para ver la versión anterior")
    .child(div().mx(px(SPACE_SM)).text_color(FAINT).child("·"))
    .child(kbd("Espacio"))
    .child("Siguiente sección")
    .child("·")
    .child(kbd("N"))
    .child("Nota")
    .into_any_element()
}
