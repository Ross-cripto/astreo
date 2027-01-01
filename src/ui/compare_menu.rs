use super::{
    controls::*,
    glass::{Glass, glass, reduce_transparency},
    theme::*,
};
use crate::{
    app_state::{AstreoView, Counts, OpenMenu},
    compare::menu::{self, MenuItem},
    utils::plural,
    workspace::compare::MenuData,
};
use gpui::{prelude::*, *};

const SPINNER_SEGMENTS: usize = 32;

pub(crate) fn spinner(id: impl Into<ElementId>) -> AnyElement {
    let frame = div().size(px(MENU_SPINNER_SIZE)).flex_shrink_0();
    if reduce_motion() {
        return frame.child(spinner_frame(0.)).into_any_element();
    }
    frame
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_millis(MENU_SPINNER_MS)).repeat(),
            |element, progress| element.child(spinner_frame(progress)),
        )
        .into_any_element()
}

fn spinner_frame(progress: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let radius = bounds.size.width / 2. - px(LIVE_RING_WIDTH);
            let center = bounds.center();
            let mut ring = PathBuilder::stroke(px(LIVE_RING_WIDTH));
            for index in 0..=SPINNER_SEGMENTS {
                let angle = std::f32::consts::TAU
                    * (progress + index as f32 / SPINNER_SEGMENTS as f32 * 0.75);
                let position = point(
                    center.x + radius * angle.cos(),
                    center.y + radius * angle.sin(),
                );
                if index == 0 {
                    ring.move_to(position);
                } else {
                    ring.line_to(position);
                }
            }
            if let Ok(path) = ring.build() {
                window.paint_path(path, MUTED);
            }
        },
    )
    .size_full()
}

pub(crate) fn separator() -> Div {
    div()
        .mx(px(SPACE_SM))
        .h(px(HAIRLINE_WIDTH))
        .bg(HAIRLINE)
        .flex_shrink_0()
}

pub(crate) fn loading_count(id: impl Into<ElementId>) -> Div {
    row()
        .text_color(MENU_DETAIL)
        .text_size(px(CAPTION_SIZE))
        .child(spinner(id))
        .child("Contando…")
}

fn unavailable_detail(error: &str) -> AnyElement {
    div()
        .min_w_0()
        .truncate()
        .text_color(MENU_DETAIL)
        .child(format!("No disponible: {error}"))
        .into_any_element()
}

fn summary_detail(
    summary: Option<&Result<(usize, crate::review::model::Stats), String>>,
    id: impl Into<ElementId>,
) -> AnyElement {
    match summary {
        Some(Ok((files, stats))) => row()
            .text_size(px(CAPTION_SIZE))
            .text_color(MENU_DETAIL)
            .child(format!("{} ·", plural(*files, "archivo", "archivos")))
            .child(stats_element(stats.added, stats.removed))
            .into_any_element(),
        Some(Err(error)) => unavailable_detail(error),
        None => loading_count(id).into_any_element(),
    }
}

fn stats_element(added: usize, removed: usize) -> Div {
    super::controls::stats(added, removed)
}

fn detail(item: &MenuItem, data: &MenuData, counts: &Counts, index: usize) -> AnyElement {
    match item {
        MenuItem::Uncommitted => {
            summary_detail(counts.uncommitted.as_ref(), ("count-uncommitted", index))
        }
        MenuItem::Base(_) => summary_detail(counts.base.as_ref(), ("count-base", index)),
        MenuItem::Worktree(sibling_index) => {
            let summary = data
                .siblings
                .get(*sibling_index)
                .and_then(|sibling| counts.worktrees.get(&sibling.path));
            match summary {
                Some(Ok(summary)) if summary.files == 0 => div()
                    .text_color(MENU_DETAIL)
                    .child("sin cambios")
                    .into_any_element(),
                Some(Ok(summary)) => {
                    stats_element(summary.stats.added, summary.stats.removed).into_any_element()
                }
                Some(Err(error)) => unavailable_detail(error),
                None => loading_count(("count-worktree", index)).into_any_element(),
            }
        }
        MenuItem::Branch(branch) => div()
            .child(super::note_card::relative_time(
                branch.tip_time,
                crate::notes::now(),
            ))
            .into_any_element(),
        MenuItem::Commit(commit) | MenuItem::FoundCommit(commit) => div()
            .child(super::note_card::relative_time(
                commit.time,
                crate::notes::now(),
            ))
            .into_any_element(),
    }
}

fn matched_label(label: String, query: &str, mono: bool) -> StyledText {
    let mut font = font(if mono { FONT_CODE } else { FONT_UI });
    let Some(range) = menu::match_range(&label, query) else {
        let color = if query.is_empty() { INK } else { MENU_DIM };
        let length = label.len();
        return StyledText::new(label).with_runs(vec![text_run(length, font, color)]);
    };
    let mut runs = Vec::new();
    if range.start > 0 {
        runs.push(text_run(range.start, font.clone(), MENU_DIM));
    }
    font.weight = FontWeight::SEMIBOLD;
    runs.push(text_run(range.len(), font.clone(), INK));
    font.weight = FontWeight::NORMAL;
    if range.end < label.len() {
        runs.push(text_run(label.len() - range.end, font, MENU_DIM));
    }
    StyledText::new(label).with_runs(runs)
}

fn item_text(item: &MenuItem, data: &MenuData, counts: &Counts, query: &str) -> Div {
    match item {
        MenuItem::Uncommitted | MenuItem::Base(_) => {
            let caption = match item {
                MenuItem::Uncommitted => "Lo que aún no está en ningún commit".to_owned(),
                _ => match &counts.base_commits {
                    Some(Ok(count)) => format!(
                        "Sus {} y lo que aún no está en ninguno",
                        plural(*count, "commit", "commits")
                    ),
                    Some(Err(error)) => format!("No disponible: {error}"),
                    None => "Sus commits y lo que aún no está en ninguno".into(),
                },
            };
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .child(matched_label(item.label(data), query, false)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(CAPTION_SIZE))
                        .text_color(MENU_CAPTION)
                        .child(caption),
                )
        }
        MenuItem::Commit(commit) | MenuItem::FoundCommit(commit) => row()
            .flex_1()
            .min_w_0()
            .gap(px(SPACE_MD))
            .child(
                div()
                    .text_size(px(GHOST_SIZE))
                    .flex_shrink_0()
                    .child(matched_label(commit.short.clone(), query, true)),
            )
            .child(div().min_w_0().truncate().child(matched_label(
                commit.subject.clone(),
                query,
                false,
            ))),
        _ => {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(matched_label(item.label(data), query, false))
        }
    }
}

fn row_icon(item: &MenuItem, current: bool) -> Div {
    let name = if current {
        "check"
    } else {
        match item {
            MenuItem::Uncommitted | MenuItem::Base(_) => "",
            MenuItem::Worktree(_) | MenuItem::Branch(_) => "branch",
            MenuItem::Commit(_) | MenuItem::FoundCommit(_) => "commit",
        }
    };
    div()
        .size(px(ICON_SIZE))
        .flex_shrink_0()
        .when(!name.is_empty(), |element| {
            element.child(icon(name).text_color(if current { LAVENDER } else { MENU_DETAIL }))
        })
}

pub fn render(view: &AstreoView, window: &Window, cx: &mut Context<AstreoView>) -> AnyElement {
    let Some(OpenMenu::Compare {
        search,
        data,
        counts,
        query,
        highlight,
        scroll,
        ..
    }) = &view.open_menu
    else {
        return div().into_any_element();
    };
    let groups = view.menu_groups();
    let max_height = window.viewport_size().height - px(MENU_WINDOW_CLEARANCE);
    let mut list = div()
        .id("compare-menu-list")
        .overflow_y_scroll()
        .track_scroll(scroll)
        .max_h(max_height)
        .py(px(SPACE_XS));
    if let Some(data) = data {
        for (group_index, group) in groups.iter().enumerate() {
            if group_index > 0 {
                list = list.child(separator());
            }
            if let Some(title) = group.kind.title() {
                list = list.child(
                    div()
                        .h(px(MENU_GROUP_HEIGHT))
                        .flex()
                        .items_center()
                        .px(px(SPACE_XL))
                        .text_size(px(MICRO_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(FAINT)
                        .child(title),
                );
            }
            for (row_index, item) in group.items.iter().enumerate() {
                let at = (group_index, row_index);
                let current = item
                    .target(data)
                    .is_some_and(|target| target == view.comparison);
                let two_lines = matches!(item, MenuItem::Uncommitted | MenuItem::Base(_));
                let row_id = group_index * menu::MAX_GROUP_ITEMS + row_index;
                let option = row()
                    .id(("compare-item", row_id))
                    .mx(px(SPACE_SM))
                    .px(px(SPACE_BASE))
                    .h(px(if two_lines {
                        MENU_DOUBLE_ROW_HEIGHT
                    } else {
                        MENU_ROW_HEIGHT
                    }))
                    .rounded(px(RADIUS_CONTROL))
                    .text_size(px(BODY_SIZE))
                    .gap(px(SPACE_BASE))
                    .when(*highlight == Some(at), |element| element.bg(MENU_HIGHLIGHT))
                    .cursor_pointer()
                    .active(|style| style.bg(FILL_PRESSED))
                    .on_hover(cx.listener(move |view, hovered, _, cx| {
                        if *hovered {
                            view.hover_compare_item(at, cx);
                        }
                    }))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.select_compare_item(at, window, cx)
                    }))
                    .child(row_icon(item, current))
                    .child(item_text(item, data, counts, query))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font(tabular_font(FONT_UI))
                            .text_size(px(CAPTION_SIZE))
                            .text_color(MENU_DETAIL)
                            .child(detail(item, data, counts, row_id)),
                    );
                list = list.child(option);
            }
            if group.hidden > 0 {
                list = list.child(
                    div()
                        .h(px(FILE_ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .pl(px(SPACE_SM + SPACE_BASE + ICON_SIZE + SPACE_BASE))
                        .text_size(px(CAPTION_SIZE))
                        .text_color(FAINT)
                        .child(format!("y {} más; sigue escribiendo", group.hidden)),
                );
            }
        }
        if groups.is_empty() {
            list = list.child(div().pt(px(MENU_EMPTY_PADDING_TOP)).px(px(SPACE_3XL)).pb(px(MENU_EMPTY_PADDING_BOTTOM)).text_center()
                .child(div().font_weight(FontWeight::MEDIUM).text_color(INK_ROW).child(format!("Nada coincide con «{query}»")))
                .child(div().mt(px(SPACE_SM)).text_size(px(CAPTION_SIZE)).text_color(MENU_CAPTION)
                    .child("Busca por el nombre de una rama o de un worktree, o por el mensaje o el hash de un commit.")));
        }
    } else if let Some(error) = &view.menu_error {
        list = list.child(
            div()
                .p(px(SPACE_XL))
                .text_size(px(CAPTION_SIZE))
                .text_color(MENU_CAPTION)
                .child(error.clone()),
        );
    } else {
        list = list.child(
            row()
                .h(px(MENU_DOUBLE_ROW_HEIGHT))
                .px(px(SPACE_XL))
                .text_color(MENU_DETAIL)
                .child(spinner("menu-data-loading"))
                .child("Leyendo comparaciones…"),
        );
    }
    if data.is_some()
        && let Some(error) = &view.menu_error
    {
        list = list.child(
            div()
                .p(px(SPACE_XL))
                .text_size(px(CAPTION_SIZE))
                .text_color(MENU_CAPTION)
                .child(error.clone()),
        );
    }
    let no_results = data.is_none() || groups.is_empty();
    let footer = row()
        .h(px(MENU_FOOTER_HEIGHT))
        .px(px(SPACE_LG))
        .text_color(MENU_DETAIL)
        .text_size(px(GHOST_SIZE))
        .when(no_results, |element| {
            element.child(kbd("esc")).child("Cerrar")
        })
        .when(!no_results, |element| {
            element
                .child(kbd("↑"))
                .child(kbd("↓"))
                .child("Elegir")
                .child(kbd("↵"))
                .child("Comparar")
        })
        .child(div().flex_1())
        .when(!no_results, |element| {
            element.child(kbd("⌘0")).child("Volver a sin commitear")
        });
    let menu = glass(div(), Glass::Menu, reduce_transparency())
        .id("compare-menu")
        .key_context("Menu")
        .flex()
        .flex_col()
        .on_mouse_down_out(cx.listener(|view, _, window, cx| view.close_menu(window, cx)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            row()
                .h(px(MENU_SEARCH_HEIGHT))
                .px(px(SPACE_XL))
                .flex_shrink_0()
                .text_color(FAINT)
                .child(icon("search"))
                .child(div().flex_1().min_w_0().child(search.clone())),
        )
        .child(separator())
        .child(list)
        .child(separator())
        .child(footer);
    deferred(
        anchored()
            .anchor(Corner::TopLeft)
            .offset(point(px(0.), px(PLATE_HEIGHT + MENU_GAP)))
            .snap_to_window_with_margin(px(SPACE_LG))
            .child(menu),
    )
    .into_any_element()
}
