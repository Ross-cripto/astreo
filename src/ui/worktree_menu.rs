use super::{
    compare_menu::spinner,
    controls::{icon, kbd, row, stats},
    theme::*,
};
use crate::{
    app_state::{AppState, AstreoView, OpenMenu},
    utils::display_name,
    workspace::WorktreeSummary,
};
use gpui::{prelude::*, *};
use std::path::Path;

fn repository_name(repository: &Path, worktree: &Path) -> String {
    if repository.file_name().is_some_and(|name| name == ".git")
        && let Some(parent) = repository.parent()
    {
        return display_name(parent);
    }
    display_name(worktree)
}

fn display_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(relative) = path.strip_prefix(home)
    {
        if relative.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~/{}", relative.display());
    }
    path.display().to_string()
}

fn is_open(path: &Path, window: &Window, cx: &App) -> bool {
    cx.global::<AppState>().windows.iter().any(|handle| {
        handle.window_id() != window.window_handle().window_id()
            && handle
                .read(cx)
                .is_ok_and(|view| view.review().is_some_and(|review| review.worktree == path))
    })
}

fn summary_detail(summary: Option<&Result<WorktreeSummary, String>>, index: usize) -> AnyElement {
    match summary {
        Some(Ok(summary)) if summary.files == 0 => div().child("sin cambios").into_any_element(),
        Some(Ok(summary)) => stats(summary.stats.added, summary.stats.removed).into_any_element(),
        Some(Err(_)) => div().child("No se pudo contar").into_any_element(),
        None => row()
            .gap(px(SPACE_XS))
            .child(spinner(("worktree-count", index)))
            .child("Contando…")
            .into_any_element(),
    }
}

fn menu_item(index: usize, highlighted: bool, cx: &mut Context<AstreoView>) -> Stateful<Div> {
    row()
        .id(("worktree-menu-row", index))
        .w_full()
        .h(px(MENU_DOUBLE_ROW_HEIGHT))
        .px(px(SPACE_BASE))
        .rounded(px(RADIUS_CONTROL))
        .text_size(px(BODY_SIZE))
        .text_color(INK)
        .cursor_pointer()
        .when(highlighted, |item| item.bg(MENU_HIGHLIGHT))
        .hover(|style| style.bg(MENU_HIGHLIGHT))
        .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
            if !*hovered {
                return;
            }
            if let Some(OpenMenu::Worktrees { highlight, .. }) = &mut view.open_menu {
                *highlight = index;
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.select_worktree_item(index, window, cx);
        }))
}

fn worktree_row(
    index: usize,
    path: &Path,
    branch: &str,
    highlighted: bool,
    summary: Option<&Result<WorktreeSummary, String>>,
    window: &Window,
    cx: &mut Context<AstreoView>,
) -> Stateful<Div> {
    let current = index == 0;
    let opened = !current && is_open(path, window, cx);
    let detail = if current {
        row()
            .child("Esta ventana")
            .child(icon("check").size(px(ICON_SMALL)).text_color(LAVENDER))
            .into_any_element()
    } else {
        summary_detail(summary, index)
    };
    menu_item(index, highlighted, cx)
        .gap(px(SPACE_LG))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(SPACE_XXS))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(branch.to_owned()),
                )
                .child(
                    div()
                        .truncate()
                        .font_family(FONT_CODE)
                        .text_size(px(MICRO_SIZE))
                        .text_color(MENU_DETAIL)
                        .child(display_path(path)),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(SPACE_XXS))
                .text_size(px(CAPTION_SIZE))
                .text_color(MENU_DETAIL)
                .child(detail)
                .when(opened, |details| {
                    details.child(kbd("Abierto").bg(FILL).text_color(INK_ROW))
                }),
        )
}

fn footer() -> Div {
    row()
        .h(px(MENU_FOOTER_HEIGHT))
        .px(px(SPACE_LG))
        .justify_between()
        .border_t(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .text_size(px(GHOST_SIZE))
        .text_color(MENU_DETAIL)
        .child(
            row()
                .gap(px(SPACE_XS))
                .child(kbd("↑↓"))
                .child("Elegir ·")
                .child(kbd("↵"))
                .child("Abrir en su ventana"),
        )
        .child(row().gap(px(SPACE_XS)).child(kbd("esc")).child("Cerrar"))
}

pub fn render(view: &AstreoView, window: &Window, cx: &mut Context<AstreoView>) -> AnyElement {
    let Some(OpenMenu::Worktrees {
        focus,
        highlight,
        rows,
        summaries,
        scroll,
        ..
    }) = &view.open_menu
    else {
        return div().into_any_element();
    };
    let Some(review) = view.review() else {
        return div().into_any_element();
    };
    let mut items = Vec::with_capacity(rows.len());
    for (index, (path, branch)) in rows.iter().enumerate() {
        items.push(worktree_row(
            index,
            path,
            branch,
            index == *highlight,
            summaries.get(path),
            window,
            cx,
        ));
    }
    let folder_index = rows.len();
    let folder = div()
        .pt(px(SPACE_SM))
        .mt(px(SPACE_SM))
        .border_t(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .child(
            menu_item(folder_index, folder_index == *highlight, cx)
                .h(px(MENU_ROW_HEIGHT))
                .justify_between()
                .child(row().child(icon("folder")).child("Abrir otra carpeta…"))
                .child(kbd("⌘O")),
        );
    let menu = div()
        .id("worktree-menu")
        .key_context("Menu")
        .track_focus(focus)
        .w(px(WORKTREE_MENU_WIDTH))
        .bg(POPOVER)
        .border(px(HAIRLINE_WIDTH))
        .border_color(WINDOW_EDGE)
        .rounded(px(RADIUS_WINDOW))
        .shadow(vec![MENU_SHADOW])
        .overflow_hidden()
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(|view, _, window, cx| {
            view.close_menu(window, cx);
        }))
        .child(
            row()
                .h(px(MENU_FOOTER_HEIGHT))
                .px(px(SPACE_XL))
                .text_size(px(CAPTION_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(MENU_DIM)
                .child(format!(
                    "Worktrees de {}",
                    repository_name(&review.repository, &review.worktree)
                )),
        )
        .when_some(view.menu_error.as_ref(), |element, error| {
            element.child(
                div()
                    .px(px(SPACE_XL))
                    .py(px(SPACE_SM))
                    .text_size(px(CAPTION_SIZE))
                    .text_color(MENU_CAPTION)
                    .child(error.clone()),
            )
        })
        .child(
            div()
                .id("worktree-menu-list")
                .p(px(SPACE_SM))
                .max_h(
                    (window.viewport_size().height - px(MENU_WINDOW_CLEARANCE))
                        .max(px(MENU_ROW_HEIGHT)),
                )
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(items)
                .child(folder),
        )
        .child(footer());
    deferred(
        anchored()
            .anchor(Corner::TopLeft)
            .offset(point(px(0.), px(PLATE_HEIGHT + MENU_GAP)))
            .snap_to_window_with_margin(px(SPACE_LG))
            .child(menu),
    )
    .into_any_element()
}
