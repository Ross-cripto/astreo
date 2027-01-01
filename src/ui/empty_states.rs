use super::{controls::*, theme::*};
use crate::{
    app_state::AstreoView,
    review::model::ReviewSet,
    utils::{display_name, plural},
    workspace::OpenError,
};
use gpui::{prelude::*, *};
use std::path::Path;

fn panel() -> Div {
    div().size_full().px(px(SPACE_MD)).pb(px(SPACE_MD))
}

fn scroll_surface() -> Stateful<Div> {
    div()
        .id("empty-state-body")
        .size_full()
        .overflow_y_scroll()
        .rounded(px(RADIUS_PANEL))
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .bg(PANE)
}

fn centered() -> Div {
    div()
        .min_h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .py(px(SPACE_4XL))
        .gap(px(EMPTY_GAP))
}

pub fn loading(path: &Path) -> Div {
    panel().child(
        scroll_surface().child(
            centered()
                .child(
                    svg()
                        .path("brand/astreo-glyph.svg")
                        .size(px(EMPTY_GLYPH_SIZE))
                        .opacity(DISABLED_OPACITY),
                )
                .child(
                    div()
                        .text_color(MUTED)
                        .child(format!("Leyendo {}…", display_name(path))),
                ),
        ),
    )
}

fn recent_rows(view: &AstreoView, current: Option<&ReviewSet>) -> Option<Div> {
    let mut rows = div()
        .w(px(EMPTY_TEXT_WIDTH))
        .mt(px(SPACE_LG))
        .text_size(px(CAPTION_SIZE))
        .text_color(FAINT);
    if let Some(current) = current {
        let worktrees: Vec<_> = view
            .home
            .iter()
            .filter(|summary| {
                summary.worktree != current.worktree
                    && summary.repository == current.repository
                    && summary.files > 0
            })
            .collect();
        if worktrees.is_empty() {
            return None;
        }
        rows = rows.child("Donde sí hay cambios");
        for (index, summary) in worktrees.into_iter().enumerate() {
            rows = rows.child(worktree_link(
                view,
                ("other-worktree", index),
                summary.worktree.clone(),
                summary.branch.clone(),
                "branch",
                (summary.unreadable > 0).then(|| {
                    let count = summary.unreadable;
                    format!("{count} {} sin leer", plural(count, "archivo", "archivos"))
                }),
                Some(summary.stats),
            ));
        }
        return Some(rows);
    }
    if view.recents.is_empty() {
        return None;
    }
    rows = rows.child("Recientes");
    for (index, recent) in view.recents.iter().enumerate() {
        rows = rows.child(recent_link(view, recent, ("empty-recent", index)));
    }
    Some(rows)
}

fn empty_body(
    glyph: AnyElement,
    title: String,
    explanation: impl Into<SharedString>,
    action: AnyElement,
    recents: Option<Div>,
) -> Div {
    panel().child(
        scroll_surface().child(
            centered()
                .child(glyph)
                .child(
                    div()
                        .text_size(px(TITLE_LG_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .w(px(EMPTY_TEXT_WIDTH))
                        .text_center()
                        .text_color(MUTED)
                        .line_height(relative(BODY_LINE_HEIGHT))
                        .child(explanation.into()),
                )
                .child(action)
                .children(recents),
        ),
    )
}

pub fn clean(view: &AstreoView, review: &ReviewSet, cx: &mut Context<AstreoView>) -> Div {
    empty_body(
        svg()
            .path("brand/astreo-glyph-same.svg")
            .size(px(EMPTY_GLYPH_SIZE))
            .into_any_element(),
        format!("Nada sin commitear en {}", review.branch),
        "Todo lo de este worktree ya está en un commit. Lo de antes y lo de ahora coinciden.",
        button("Comparar con…", ButtonVariant::Secondary, "clean-compare")
            .child(kbd("⌘K"))
            .on_click(cx.listener(|view, _, window, cx| view.toggle_compare_menu(window, cx)))
            .into_any_element(),
        recent_rows(view, Some(review)),
    )
}

pub fn error(view: &AstreoView, error: &OpenError) -> Div {
    let explanation = match error {
        OpenError::NotGit(_) => {
            "Astreo usa git para saber qué cambió. Abre la carpeta de un repositorio o la de uno de sus worktrees. Si eliges una subcarpeta, Astreo encuentra la raíz solo."
        }
        OpenError::GitMissing => {
            "Instala las herramientas de línea de comandos de Xcode para leer este repositorio."
        }
        OpenError::Missing(_) => {
            "La carpeta se movió o se borró. Abre otra carpeta o elige una reciente."
        }
        OpenError::Failed(_) | OpenError::WorktreeChanged | OpenError::ComparisonGone(_) => {
            "No se pudieron leer los cambios. Puedes recargar con ⌘R o abrir otra carpeta."
        }
    };
    let action = open_folder_button(ButtonVariant::PrimaryLarge, "open-folder-error");
    empty_body(
        icon("folder")
            .size(px(EMPTY_FOLDER_SIZE))
            .text_color(FAINT)
            .into_any_element(),
        error.to_string(),
        explanation,
        action.into_any_element(),
        recent_rows(view, None),
    )
}

pub fn compared_clean(_: &AstreoView, review: &ReviewSet, cx: &mut Context<AstreoView>) -> Div {
    let (title, explanation) = crate::compare::menu::empty_texts(&review.comparison);
    let actions = row()
        .gap(px(SPACE_XL))
        .child(
            button(
                "Volver a sin commitear",
                ButtonVariant::Secondary,
                "compared-return",
            )
            .child(kbd("⌘0"))
            .on_click(cx.listener(|view, _, _, cx| view.return_uncommitted(cx))),
        )
        .child(
            row()
                .id("compared-choose")
                .cursor_pointer()
                .text_size(px(LABEL_SIZE))
                .font_weight(FontWeight::MEDIUM)
                .rounded(px(RADIUS_ROW))
                .px(px(SPACE_SM))
                .h(px(PLATE_HEIGHT))
                .hover(|style| style.bg(FILL_SUBTLE))
                .active(|style| style.bg(FILL))
                .child("Comparar con otra cosa…")
                .child(kbd("⌘K"))
                .on_click(cx.listener(|view, _, window, cx| view.toggle_compare_menu(window, cx))),
        );
    empty_body(
        svg()
            .path("brand/astreo-glyph-same.svg")
            .size(px(EMPTY_GLYPH_SIZE))
            .into_any_element(),
        title,
        explanation,
        actions.into_any_element(),
        None,
    )
}
