use super::{controls::*, theme::*};
use crate::{
    app_state::AstreoView,
    review::model::{ReviewFile, ReviewSet},
    seen::ReviewState,
    utils::display_name,
    workspace::status::ChangeKind,
};
use gpui::{prelude::*, *};
use std::{collections::HashSet, path::PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TreeEntry {
    Directory { path: PathBuf, depth: usize },
    File { index: usize, depth: usize },
}

pub fn tree_entries(review: &ReviewSet, collapsed: &HashSet<PathBuf>) -> Vec<TreeEntry> {
    let mut directories = HashSet::new();
    let mut entries = Vec::new();
    for (index, file) in review.files.iter().enumerate() {
        let components: Vec<_> = file.path.components().collect();
        let mut path = PathBuf::new();
        let mut hidden = false;
        for (depth, component) in components
            .iter()
            .take(components.len().saturating_sub(1))
            .enumerate()
        {
            path.push(component);
            if directories.insert(path.clone()) {
                entries.push(TreeEntry::Directory {
                    path: path.clone(),
                    depth,
                });
            }
            if collapsed.contains(&path) {
                hidden = true;
                break;
            }
        }
        if !hidden {
            entries.push(TreeEntry::File {
                index,
                depth: components.len().saturating_sub(1),
            });
        }
    }
    entries
}

fn guides(depth: usize) -> Div {
    let mut guides = div().absolute().left_0().top_0().bottom_0();
    for index in 0..depth {
        guides = guides.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(SPACE_MD + index as f32 * SPACE_XL))
                .w(px(HAIRLINE_WIDTH))
                .bg(GUIDE),
        );
    }
    guides
}

fn status(kind: &ChangeKind) -> (&'static str, Rgba) {
    match kind {
        ChangeKind::Modified | ChangeKind::Renamed { .. } => ("M", MODIFIED),
        ChangeKind::Added | ChangeKind::Untracked => ("A", ADDED),
        ChangeKind::Deleted => ("D", REMOVED_INK),
    }
}

fn review_status(view: &AstreoView, file: &ReviewFile, index: usize) -> AnyElement {
    let state = view.live.as_ref().map(|live| live.shown_state(&file.path));
    let arrival = view
        .live
        .as_ref()
        .is_some_and(|live| live.arrivals.contains(&file.path));
    status_column(
        state,
        view.is_departed(&file.path),
        arrival,
        index,
        &file.status,
    )
    .into_any_element()
}

fn status_column(
    state: Option<ReviewState>,
    departed: bool,
    arrival: bool,
    index: usize,
    kind: &ChangeKind,
) -> Div {
    let mut label = row().flex_1().min_w_0().justify_end();
    if departed {
        label = label.child(status_tag("ya sin cambios", FILL, INK_ROW));
    } else if state == Some(ReviewState::Changed) {
        label = label.child(changed_tag());
    } else if state == Some(ReviewState::Seen) {
        label = label.child(
            icon("check")
                .size(px(STATUS_ICON_SIZE))
                .text_color(LAVENDER),
        );
    } else {
        let (text, color) = status(kind);
        label = label
            .text_size(px(MICRO_SIZE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(text);
    }
    row()
        .w(px(STATUS_COLUMN_WIDTH))
        .flex_shrink_0()
        .gap(px(SPACE_XS))
        .child(label)
        .child(
            div()
                .w(px(DOT_SIZE))
                .flex_shrink_0()
                .when(arrival && !departed, |slot| {
                    slot.child(live_dot(("live-dot", index)))
                }),
        )
}

fn progress_footer(view: &AstreoView, review: &ReviewSet) -> Div {
    let seen = view.live.as_ref().map_or(0, |live| live.seen_count());
    let total = view
        .live
        .as_ref()
        .map_or(review.files.len(), |live| live.present_count());
    let minutes = view
        .live
        .as_ref()
        .map_or_else(|| review.minutes(), |live| live.remaining_minutes());
    let segments = progress_segments(view, review);
    div()
        .pt(px(SPACE_XL))
        .child(
            row()
                .justify_between()
                .font(tabular_font(FONT_UI))
                .text_size(px(CAPTION_SIZE))
                .text_color(FAINT)
                .child(format!("{seen} de {total} vistos"))
                .child(format!("≈ {minutes} min")),
        )
        .child(
            row()
                .w_full()
                .overflow_hidden()
                .gap(px(PROGRESS_GAP))
                .mt(px(SPACE_MD))
                .children(segments),
        )
}

fn progress_segments(view: &AstreoView, review: &ReviewSet) -> Vec<Div> {
    let present: Vec<_> = review
        .files
        .iter()
        .enumerate()
        .filter(|(_, file)| !view.is_departed(&file.path))
        .collect();
    let width = SIDEBAR_WIDTH - SPACE_LG - SPACE_BASE;
    let capacity = ((width + PROGRESS_GAP) / (SEGMENT_MIN_WIDTH + PROGRESS_GAP)).floor() as usize;
    let individual_count = if present.len() > capacity {
        capacity.saturating_sub(1)
    } else {
        present.len()
    };
    let mut segments = Vec::new();
    for (index, file) in present.iter().take(individual_count) {
        let state = view.live.as_ref().map(|live| live.state(&file.path));
        let color = if *index == view.current_file {
            INK
        } else if state == Some(ReviewState::Seen) {
            LAVENDER
        } else if state == Some(ReviewState::Changed) {
            MODIFIED
        } else {
            FILL_STRONG
        };
        segments.push(progress_segment(progress_weight(view, *index, file), color));
    }
    if individual_count < present.len() {
        let mut weight = 0;
        let mut seen_weight = 0;
        for (index, file) in present.iter().skip(individual_count) {
            let file_weight = progress_weight(view, *index, file);
            weight += file_weight;
            if view
                .live
                .as_ref()
                .is_some_and(|live| live.state(&file.path).is_seen())
            {
                seen_weight += file_weight;
            }
        }
        let tail = progress_segment(weight, FILL_STRONG)
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(relative(seen_weight as f32 / weight.max(1) as f32))
                    .bg(LAVENDER),
            );
        segments.push(tail);
    }
    segments
}

fn progress_weight(view: &AstreoView, index: usize, file: &ReviewFile) -> usize {
    let file = view
        .live
        .as_ref()
        .and_then(|live| live.entries.get(index))
        .map(|entry| &entry.file)
        .unwrap_or(file);
    (file.stats.added + file.stats.removed).max(1)
}

fn progress_segment(weight: usize, color: Rgba) -> Div {
    let mut segment = div()
        .min_w(px(SEGMENT_MIN_WIDTH))
        .flex_basis(px(0.))
        .flex_shrink_0()
        .h(px(PROGRESS_HEIGHT))
        .rounded(px(SPACE_XXS))
        .bg(color);
    segment.style().flex_grow = Some(weight as f32);
    segment
}

pub fn render(view: &AstreoView, cx: &mut Context<AstreoView>) -> Div {
    let Some(review) = view.review() else {
        return div();
    };
    let mut tree = div().id("file-tree").flex_1().min_h_0().overflow_y_scroll();
    for (entry_index, entry) in view.tree.iter().cloned().enumerate() {
        match entry {
            TreeEntry::Directory { path, depth } => {
                let name = display_name(&path);
                let collapsed = view.collapsed.contains(&path);
                tree = tree.child(
                    row()
                        .relative()
                        .child(guides(depth))
                        .id(("dir", entry_index))
                        .h(px(FILE_ROW_HEIGHT))
                        .pl(px(SPACE_MD + depth as f32 * SPACE_XL))
                        .pr(px(SPACE_MD))
                        .rounded(px(RADIUS_ROW))
                        .text_color(MUTED)
                        .cursor_pointer()
                        .hover(|element| element.bg(FILL_SUBTLE))
                        .child(
                            icon(if collapsed {
                                "arrow-right"
                            } else {
                                "chevron-down-small"
                            })
                            .size(px(ICON_SMALL)),
                        )
                        .child(icon("folder").size(px(HEADING_SIZE)))
                        .child(div().min_w_0().truncate().child(name))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.toggle_directory(path.clone(), cx);
                        })),
                );
            }
            TreeEntry::File { index, depth } => {
                let file = &review.files[index];
                let displayed = if index == view.current_file {
                    view.shown_file()
                } else {
                    None
                };
                let sections = displayed
                    .unwrap_or(file)
                    .text()
                    .map(|text| text.sections.as_slice())
                    .unwrap_or_default();
                let current = index == view.current_file;
                let seen = view
                    .live
                    .as_ref()
                    .is_some_and(|live| live.shown_state(&file.path).is_seen());
                let departed = view.is_departed(&file.path);
                tree = tree.child(
                    row()
                        .relative()
                        .child(guides(depth))
                        .id(("file", index))
                        .h(px(FILE_ROW_HEIGHT))
                        .gap(px(SPACE_MD))
                        .pl(px(SPACE_MD + depth as f32 * SPACE_XL))
                        .pr(px(SPACE_MD))
                        .rounded(px(RADIUS_ROW))
                        .when(current, |element| element.bg(FILL))
                        .text_color(if current {
                            INK
                        } else if seen {
                            MUTED
                        } else {
                            INK_ROW
                        })
                        .when(departed, |element| element.opacity(DISABLED_OPACITY))
                        .cursor_pointer()
                        .hover(|element| element.bg(FILL))
                        .child(icon("file").size(px(HEADING_SIZE)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(display_name(&file.path)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .font(tabular_font(FONT_UI))
                                .text_size(px(MICRO_SIZE))
                                .text_color(FAINT)
                                .child(sections.len().to_string()),
                        )
                        .child(review_status(view, file, index))
                        .on_click(cx.listener(move |view, _, _, cx| view.select(index, 0, cx))),
                );
                if current {
                    for (section_index, section) in sections.iter().enumerate() {
                        tree = tree.child(
                            row()
                                .relative()
                                .child(guides(depth + 1))
                                .id(("symbol", section_index))
                                .h(px(SECTION_ROW_HEIGHT))
                                .pl(px(SPACE_4XL + depth as f32 * SPACE_XL))
                                .pr(px(SPACE_MD))
                                .rounded(px(RADIUS_ROW))
                                .text_size(px(CAPTION_SIZE))
                                .text_color(if view.current_section == section_index {
                                    INK
                                } else {
                                    MUTED
                                })
                                .cursor_pointer()
                                .hover(|element| element.bg(FILL_SUBTLE))
                                .child(dot(section.is_new))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(FONT_CODE)
                                        .text_size(px(MICRO_SIZE))
                                        .child(section.title.clone()),
                                )
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.select(index, section_index, cx)
                                })),
                        );
                    }
                }
            }
        }
    }
    div()
        .w(px(SIDEBAR_WIDTH))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .pl(px(SPACE_LG))
        .pr(px(SPACE_BASE))
        .pt(px(SPACE_BASE))
        .pb(px(CARD_GAP))
        .child(
            row()
                .h(px(FILE_ROW_HEIGHT))
                .mb(px(SPACE_LG))
                .text_size(px(MICRO_SIZE))
                .font(tabular_font(FONT_UI))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(FAINT)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(crate::compare::menu::sidebar_header(
                            &review.comparison,
                            view.live
                                .as_ref()
                                .map_or(review.files.len(), |live| live.present_count()),
                        )),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .p(px(SPACE_XS))
                        .bg(FILL)
                        .rounded(px(RADIUS_SM))
                        .child(icon("view-tree")),
                )
                .child(
                    div()
                        .opacity(DISABLED_OPACITY)
                        .child(icon("view-reading-order")),
                ),
        )
        .child(tree)
        .child(progress_footer(view, &review))
}

#[cfg(test)]
mod tests {
    use super::{ChangeKind, ReviewState, STATUS_COLUMN_WIDTH, status_column};
    use gpui::{Styled, px};

    #[test]
    fn status_column_width_is_constant() {
        let cases = [
            (ReviewState::Pending, false, false),
            (ReviewState::Seen, false, false),
            (ReviewState::Changed, false, false),
            (ReviewState::Pending, true, false),
            (ReviewState::Changed, false, true),
        ];
        for (state, departed, arrival) in cases {
            let mut column =
                status_column(Some(state), departed, arrival, 0, &ChangeKind::Modified);
            assert_eq!(
                column.style().size.width,
                Some(px(STATUS_COLUMN_WIDTH).into())
            );
        }
    }
}
