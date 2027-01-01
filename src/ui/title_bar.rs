use super::{
    controls::{self, *},
    theme::*,
};
use crate::{
    app_state::{AstreoView, OpenMenu, Screen},
    review::model::ReviewSet,
    utils::display_name,
};
use gpui::{prelude::*, *};

pub fn render(
    view: &AstreoView,
    review: Option<&ReviewSet>,
    window: &Window,
    cx: &mut Context<AstreoView>,
) -> Div {
    let mut title = row()
        .h(px(TITLEBAR_HEIGHT))
        .flex_shrink_0()
        .pl(px(TRAFFIC_LIGHT_CLEARANCE))
        .pr(px(SPACE_XL))
        .gap(px(SPACE_LG));
    if let Some(review) = review {
        title = title
            .child(branch_plate(view, review, window, cx))
            .child(comparison_plate(view, review, window, cx))
            .child(div().flex_1());
        if review.files.is_empty() {
            return title.child(notes_button(view, cx));
        }
        title = title
            .child(
                row()
                    .gap_0()
                    .p(px(SPACE_XXS))
                    .rounded(px(RADIUS_CONTROL))
                    .bg(FILL_SUBTLE)
                    .flex_shrink_0()
                    .border(px(HAIRLINE_WIDTH))
                    .border_color(SEGMENT_BORDER)
                    .child(
                        row()
                            .text_size(px(LABEL_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .h(px(SPACE_3XL))
                            .px(px(SPACE_LG))
                            .rounded(px(RADIUS_MD))
                            .bg(FILL_STRONG)
                            .shadow(vec![SEGMENT_SHADOW])
                            .child(icon("view-ghost").size(px(ICON_SMALL)))
                            .child("Fantasma"),
                    )
                    .child(
                        row()
                            .text_size(px(LABEL_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .h(px(SPACE_3XL))
                            .px(px(SPACE_LG))
                            .opacity(DISABLED_OPACITY)
                            .text_color(MUTED)
                            .child(icon("view-map").size(px(ICON_SMALL)))
                            .child("Mapa"),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .opacity(DISABLED_OPACITY)
                    .text_color(MUTED)
                    .text_size(px(CAPTION_SIZE))
                    .child("Sin agente detectado"),
            )
            .child(controls::stats(
                review.stats().added,
                review.stats().removed,
            ))
            .child(notes_button(view, cx));
    } else {
        let identity = match &view.screen {
            Screen::Loading(path) | Screen::Error { path, .. } => row()
                .min_w_0()
                .h(px(FILE_ROW_HEIGHT))
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_ROW))
                .bg(FILL)
                .text_size(px(LABEL_SIZE))
                .font_weight(FontWeight::MEDIUM)
                .child(icon("folder"))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(display_name(path)),
                ),
            _ => row()
                .child(
                    svg()
                        .path("brand/astreo-glyph-small.svg")
                        .size(px(SPACE_2XL)),
                )
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Astreo")),
        };
        title = title
            .child(identity)
            .child(div().flex_1())
            .child(open_folder_button(
                ButtonVariant::Secondary,
                "open-folder-title",
            ));
    }
    title
}

fn notes_button(view: &AstreoView, cx: &mut Context<AstreoView>) -> Stateful<Div> {
    let count = view.open_note_count();
    row()
        .id("toggle-notes")
        .h(px(FILE_ROW_HEIGHT))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_ROW))
        .text_size(px(LABEL_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .when(view.notes_page_open(), |element| element.bg(FILL))
        .cursor_pointer()
        .hover(|style| style.bg(FILL_STRONG))
        .active(|style| style.bg(FILL_PRESSED))
        .child(icon("notes"))
        .when(count > 0, |element| element.child(count.to_string()))
        .on_click(cx.listener(|view, _, window, cx| view.toggle_notes(window, cx)))
}

fn branch_plate(
    view: &AstreoView,
    review: &ReviewSet,
    window: &Window,
    cx: &mut Context<AstreoView>,
) -> Div {
    let opened = matches!(view.open_menu, Some(OpenMenu::Worktrees { .. }));
    div()
        .relative()
        .min_w_0()
        .flex_shrink()
        .max_w(px(PLATE_BRANCH_MAX_WIDTH))
        .child(
            row()
                .id("worktree-plate")
                .min_w_0()
                .h(px(PLATE_HEIGHT))
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_ROW))
                .text_size(px(LABEL_SIZE))
                .font_weight(FontWeight::MEDIUM)
                .when(opened, |element| element.bg(FILL))
                .cursor_pointer()
                .hover(|style| style.bg(FILL_SUBTLE))
                .active(|style| style.bg(FILL))
                .child(
                    div()
                        .size(px(ICON_TILE))
                        .flex_shrink_0()
                        .rounded(px(RADIUS_SM))
                        .child(icon("branch")),
                )
                .child(div().min_w_0().truncate().child(review.branch.clone()))
                .child(icon("chevron-down-small").flex_shrink_0())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, window, cx| {
                        cx.stop_propagation();
                        if opened {
                            view.close_menu(window, cx);
                        } else {
                            view.toggle_worktree_menu(window, cx);
                        }
                    }),
                ),
        )
        .when(opened, |element| {
            element.child(super::worktree_menu::render(view, window, cx))
        })
}

fn comparison_plate(
    view: &AstreoView,
    review: &ReviewSet,
    window: &Window,
    cx: &mut Context<AstreoView>,
) -> Div {
    use crate::workspace::compare::CompareTarget;
    let opened = matches!(view.open_menu, Some(OpenMenu::Compare { .. }));
    let comparing = view.comparison != CompareTarget::Uncommitted;
    let (prefix, name, is_hash) = if let Some(target) = &view.pending_comparison {
        crate::compare::menu::pending_label(target, &view.siblings)
    } else {
        let (prefix, name) = crate::compare::menu::plate_label(&review.comparison);
        (
            prefix,
            name,
            matches!(review.comparison.target, CompareTarget::Commit { .. }),
        )
    };
    let pending = view.pending_comparison.is_some();
    let mut label = div()
        .min_w_0()
        .truncate()
        .max_w(px(PLATE_COMPARE_MAX_WIDTH));
    if !prefix.is_empty() {
        let prefix_color = if pending { MUTED } else { MENU_DIM };
        let prefix_text = format!("{prefix} ");
        let prefix_length = prefix_text.len();
        let name_length = name.len();
        let mut name_font = font(if is_hash { FONT_CODE } else { FONT_UI });
        name_font.weight = if comparing {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        label = label.child(
            StyledText::new(format!("{prefix_text}{name}")).with_runs(vec![
                text_run(prefix_length, font(FONT_UI), prefix_color),
                text_run(name_length, name_font, plate_text_color(pending, comparing)),
            ]),
        );
    } else {
        label = label
            .text_color(plate_text_color(pending, comparing))
            .font_weight(FontWeight::MEDIUM)
            .child(name);
    }
    let plate = row()
        .id("comparison-plate")
        .h(px(PLATE_HEIGHT))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_ROW))
        .text_size(px(LABEL_SIZE))
        .min_w_0()
        .flex_shrink()
        .when(comparing || opened, |element| element.bg(FILL))
        .cursor_pointer()
        .hover(|style| style.bg(FILL_SUBTLE))
        .active(|style| style.bg(FILL))
        .child(label)
        .child(if pending {
            div()
                .size(px(ICON_SIZE))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(super::compare_menu::spinner("comparison-pending"))
                .into_any_element()
        } else {
            icon("chevron-down-small")
                .flex_shrink_0()
                .into_any_element()
        })
        .when(comparing, |element| {
            element.child(
                div()
                    .id("return-uncommitted")
                    .size(px(PLATE_CLOSE_SIZE))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_XS))
                    .hover(|style| style.bg(FILL_STRONG))
                    .active(|style| style.bg(FILL_PRESSED))
                    .child(
                        icon("close")
                            .size(px(PLATE_CLOSE_ICON_SIZE))
                            .text_color(MUTED),
                    )
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .tooltip(|_, cx| cx.new(|_| ReturnTooltip).into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        cx.stop_propagation();
                        view.close_menu(window, cx);
                        view.return_uncommitted(cx);
                    })),
            )
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                if opened {
                    view.close_menu(window, cx);
                } else {
                    view.toggle_compare_menu(window, cx);
                }
            }),
        );
    div()
        .relative()
        .min_w_0()
        .flex_shrink()
        .child(plate)
        .when(opened, |element| {
            element.child(super::compare_menu::render(view, window, cx))
        })
}

fn plate_text_color(pending: bool, comparing: bool) -> Rgba {
    if pending {
        return INK_ROW;
    }
    if comparing {
        return INK;
    }
    MUTED
}

struct ReturnTooltip;

impl Render for ReturnTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .px(px(SPACE_MD))
            .py(px(SPACE_XS))
            .rounded(px(RADIUS_MD))
            .bg(POPOVER)
            .text_color(INK)
            .text_size(px(CAPTION_SIZE))
            .child("Volver a sin commitear")
            .child(kbd("⌘0"))
    }
}
