use super::theme::*;
use crate::{
    app_state::AstreoView,
    recents::Recent,
    utils::{display_name, plural},
};
use gpui::{prelude::*, *};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy)]
pub enum ButtonVariant {
    Primary,
    PrimaryLarge,
    Secondary,
}

pub fn row() -> Div {
    div().flex().items_center().gap(px(SPACE_SM))
}

pub fn text_run(len: usize, font: Font, color: impl Into<Hsla>) -> TextRun {
    TextRun {
        len,
        font,
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

pub fn avatar() -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(SPACE_2XL))
        .flex_shrink_0()
        .rounded_full()
        .bg(linear_gradient(
            NOTE_AVATAR_ANGLE,
            linear_color_stop(NOTE_AVATAR_TOP, 0.),
            linear_color_stop(NOTE_AVATAR_BOTTOM, 1.),
        ))
        .child(
            icon("person")
                .size(px(CAPTION_SIZE))
                .text_color(ON_LAVENDER),
        )
}

pub fn icon_button(id: impl Into<ElementId>, name: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(SPACE_3XL))
        .flex_shrink_0()
        .rounded(px(RADIUS_MD))
        .cursor_pointer()
        .hover(|style| style.bg(FILL_STRONG))
        .active(|style| style.bg(FILL_PRESSED))
        .child(icon(name).size(px(ICON_SMALL)))
}

pub fn text_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .px(px(SPACE_MD))
        .h(px(SECONDARY_BUTTON_HEIGHT))
        .rounded(px(RADIUS_MD))
        .text_size(px(LABEL_SIZE))
        .font_weight(FontWeight::MEDIUM)
        .text_color(INK)
        .cursor_pointer()
        .hover(|style| style.bg(FILL_STRONG))
        .active(|style| style.bg(FILL_PRESSED))
        .child(label)
}

pub fn icon(name: &str) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(ICON_SIZE))
        .flex_shrink_0()
        .text_color(MUTED)
}

pub fn tabular_font(family: &str) -> Font {
    let mut font = gpui::font(family.to_owned());
    font.features = FontFeatures(Arc::new(vec![("tnum".into(), 1), ("calt".into(), 0)]));
    font
}

pub fn kbd(label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(KBD_HEIGHT))
        .min_w(px(KBD_HEIGHT))
        .px(px(RADIUS_SM))
        .rounded(px(RADIUS_XS))
        .bg(KBD_FILL)
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .shadow(vec![KBD_SHADOW])
        .text_size(px(KBD_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(MUTED)
        .child(label)
}

fn button_shape(label: impl Into<SharedString>, variant: ButtonVariant) -> Div {
    let element = row().flex_shrink_0().child(label.into());
    match variant {
        ButtonVariant::Primary | ButtonVariant::PrimaryLarge => element
            .h(px(if matches!(variant, ButtonVariant::PrimaryLarge) {
                BUTTON_LARGE_HEIGHT
            } else {
                BUTTON_HEIGHT
            }))
            .pl(px(if matches!(variant, ButtonVariant::PrimaryLarge) {
                PRIMARY_LARGE_PADDING_LEFT
            } else {
                PRIMARY_PADDING_LEFT
            }))
            .pr(px(PRIMARY_PADDING_RIGHT))
            .rounded(px(if matches!(variant, ButtonVariant::PrimaryLarge) {
                RADIUS_PILL
            } else {
                RADIUS_CONTROL
            }))
            .text_size(px(BODY_SIZE))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(LAVENDER_DEEP)
            .text_color(ON_LAVENDER)
            .shadow(vec![PRIMARY_SHADOW]),
        ButtonVariant::Secondary => element
            .h(px(SECONDARY_BUTTON_HEIGHT))
            .pl(px(SECONDARY_PADDING_LEFT))
            .pr(px(SECONDARY_PADDING_RIGHT))
            .rounded(px(RADIUS_ROW))
            .text_size(px(LABEL_SIZE))
            .font_weight(FontWeight::MEDIUM)
            .bg(FILL)
            .text_color(INK),
    }
}

pub fn button(
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    id: impl Into<ElementId>,
) -> Stateful<Div> {
    let element = button_shape(label, variant).id(id).cursor_pointer();
    match variant {
        ButtonVariant::Primary | ButtonVariant::PrimaryLarge => element
            .hover(|style| style.bg(PRIMARY_HOVER))
            .active(|style| style.bg(PRIMARY_ACTIVE)),
        ButtonVariant::Secondary => element
            .hover(|style| style.bg(FILL_STRONG))
            .active(|style| style.bg(FILL_PRESSED)),
    }
}

pub fn primary_kbd(label: &'static str) -> Div {
    kbd(label).bg(PRIMARY_KBD_FILL).text_color(ON_LAVENDER)
}

pub fn open_folder_button(variant: ButtonVariant, id: impl Into<ElementId>) -> Stateful<Div> {
    let label = if matches!(variant, ButtonVariant::PrimaryLarge) {
        "Abrir otra carpeta…"
    } else {
        "Abrir carpeta…"
    };
    let shortcut = match variant {
        ButtonVariant::Primary | ButtonVariant::PrimaryLarge => primary_kbd("⌘O"),
        ButtonVariant::Secondary => kbd("⌘O"),
    };
    button(label, variant, id)
        .child(shortcut)
        .on_click(|_, window, app| crate::app_state::prompt_folder(window, app))
}

pub fn disabled_button(label: &'static str) -> Div {
    button_shape(label, ButtonVariant::Secondary)
        .opacity(DISABLED_OPACITY)
        .cursor_default()
}

pub fn stats(added: usize, removed: usize) -> Div {
    row()
        .flex_shrink_0()
        .font(tabular_font(FONT_CODE))
        .text_size(px(CODE_META_SIZE))
        .child(div().text_color(ADDED_INK).child(format!("+{added}")))
        .child(div().text_color(REMOVED_INK).child(format!("−{removed}")))
}

pub fn dot(is_new: bool) -> Div {
    div()
        .size(px(DOT_SIZE))
        .rounded_full()
        .flex_shrink_0()
        .bg(if is_new { ADDED } else { MODIFIED })
}

pub fn code_font() -> Font {
    let mut font = gpui::font(FONT_CODE);
    font.features = FontFeatures::disable_ligatures();
    font
}

pub fn worktree_link(
    view: &AstreoView,
    id: impl Into<ElementId>,
    path: PathBuf,
    label: String,
    icon_name: &str,
    detail: Option<String>,
    changes: Option<crate::review::model::Stats>,
) -> Stateful<Div> {
    let reuse_window = matches!(
        view.screen,
        crate::app_state::Screen::Inicio { .. } | crate::app_state::Screen::Error { .. }
    );
    row()
        .id(id)
        .h(px(EMPTY_ROW_HEIGHT))
        .px(px(SPACE_MD))
        .rounded(px(RADIUS_ROW))
        .cursor_pointer()
        .hover(|element| element.bg(FILL))
        .active(|element| element.bg(FILL_STRONG))
        .child(icon(icon_name))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(INK)
                .child(label),
        )
        .when_some(detail, |element, detail| {
            element.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(FAINT)
                    .child(detail),
            )
        })
        .when_some(changes, |element, changes| {
            element.child(stats(changes.added, changes.removed))
        })
        .on_click(move |_, window, app| {
            let target = if reuse_window {
                crate::app_state::root_handle(window)
                    .map(crate::app_state::OpenTarget::Reuse)
                    .unwrap_or(crate::app_state::OpenTarget::NewWindow)
            } else {
                crate::app_state::OpenTarget::NewWindow
            };
            let path = path.clone();
            app.defer(move |app| crate::app_state::open_path(path, target, app));
        })
}

pub fn recent_link(view: &AstreoView, recent: &Recent, id: impl Into<ElementId>) -> Stateful<Div> {
    let summary = view
        .home
        .iter()
        .find(|summary| summary.worktree == recent.path);
    let unavailable = view
        .unavailable_recents
        .iter()
        .find(|(path, _)| path == &recent.path);
    let detail = if let Some((_, reason)) = unavailable {
        Some(format!("No disponible · {reason}"))
    } else {
        summary.map(|summary| {
            let repository = repository_name(&summary.repository);
            if summary.unreadable > 0 {
                format!(
                    "{repository} · {} {} sin leer",
                    summary.unreadable,
                    plural(summary.unreadable, "archivo", "archivos")
                )
            } else {
                repository
            }
        })
    };
    worktree_link(
        view,
        id,
        recent.path.clone(),
        display_name(&recent.path),
        if summary.is_some() {
            "branch"
        } else {
            "folder"
        },
        detail,
        summary.map(|summary| summary.stats),
    )
}

pub fn repository_name(repository: &std::path::Path) -> String {
    repository
        .parent()
        .map(display_name)
        .unwrap_or_else(|| display_name(repository))
}

pub fn changed_tag() -> Div {
    status_tag("cambió", MODIFIED_FILL, MODIFIED)
}

pub fn status_tag(label: &'static str, fill: Rgba, ink: Rgba) -> Div {
    div()
        .flex_shrink_0()
        .px(px(TAG_PADDING_X))
        .py(px(TAG_PADDING_Y))
        .rounded(px(RADIUS_XS))
        .text_size(px(KBD_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(fill)
        .text_color(ink)
        .child(label)
}

#[allow(unexpected_cfgs)]
pub fn reduce_motion() -> bool {
    use objc::{class, msg_send, sel, sel_impl};
    // NSWorkspace owns the shared object; the accessibility query transfers no ownership.
    unsafe {
        let workspace: *mut objc::runtime::Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduced: objc::runtime::BOOL =
            msg_send![workspace, accessibilityDisplayShouldReduceMotion];
        reduced != objc::runtime::NO
    }
}

pub fn live_dot(id: impl Into<ElementId>) -> AnyElement {
    let center = div().size(px(DOT_SIZE)).rounded_full().bg(ADDED);
    if reduce_motion() {
        return center.into_any_element();
    }
    div()
        .relative()
        .size(px(DOT_SIZE))
        .flex_shrink_0()
        .child(center)
        .child(
            div()
                .absolute()
                .rounded_full()
                .border(px(LIVE_RING_WIDTH))
                .border_color(ADDED)
                .with_animation(
                    id,
                    Animation::new(std::time::Duration::from_millis(LIVE_PULSE_MS))
                        .repeat()
                        .with_easing(ease_out_quint()),
                    |ring, progress| {
                        let growth = LIVE_RING_GROWTH * progress;
                        ring.left(px(-growth))
                            .top(px(-growth))
                            .size(px(DOT_SIZE + growth * 2.))
                            .opacity(1. - progress)
                    },
                ),
        )
        .into_any_element()
}
