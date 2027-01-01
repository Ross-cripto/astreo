use super::{controls::*, theme::*};
use crate::{
    app_state::{self, AstreoView, Screen},
    utils::{display_name, plural},
    workspace::WorktreeSummary,
};
use gpui::{prelude::*, *};
use std::{path::PathBuf, time::SystemTime};

const MORNING_START: u32 = 6;
const AFTERNOON_START: u32 = 12;
const NIGHT_START: u32 = 20;
const MINUTES_PER_HOUR: u64 = 60;
const MINUTES_PER_DAY: u64 = 24 * MINUTES_PER_HOUR;
const SECONDS_PER_MINUTE: u64 = 60;
const CALENDAR_UNIT_HOUR: usize = 1 << 5;

pub fn greeting(hour: u32) -> &'static str {
    if (MORNING_START..AFTERNOON_START).contains(&hour) {
        return "Buenos días";
    }
    if (AFTERNOON_START..NIGHT_START).contains(&hour) {
        return "Buenas tardes";
    }
    "Buenas noches"
}

#[allow(unexpected_cfgs)]
pub fn local_hour() -> u32 {
    use objc::{class, msg_send, sel, sel_impl};
    // Foundation returns shared, autoreleased objects; these messages do not transfer ownership.
    unsafe {
        let calendar: *mut objc::runtime::Object = msg_send![class!(NSCalendar), currentCalendar];
        let date: *mut objc::runtime::Object = msg_send![class!(NSDate), date];
        let hour: isize = msg_send![calendar, component: CALENDAR_UNIT_HOUR fromDate: date];
        hour as u32
    }
}

fn elapsed_label(time: Option<SystemTime>) -> String {
    let minutes = time
        .and_then(|time| time.elapsed().ok())
        .map(|duration| duration.as_secs() / SECONDS_PER_MINUTE)
        .unwrap_or(0);
    if minutes < 1 {
        "ahora".into()
    } else if minutes < MINUTES_PER_HOUR {
        format!("hace {minutes} min")
    } else if minutes < MINUTES_PER_DAY {
        format!("hace {} h", minutes / MINUTES_PER_HOUR)
    } else {
        format!(
            "hace {}",
            plural((minutes / MINUTES_PER_DAY) as usize, "día", "días")
        )
    }
}

fn open_click(path: PathBuf) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, app| {
        let target = match app_state::root_handle(window) {
            Some(handle) => app_state::OpenTarget::Reuse(handle),
            None => app_state::OpenTarget::NewWindow,
        };
        let path = path.clone();
        app.defer(move |app| app_state::open_path(path, target, app));
    }
}

fn well() -> Div {
    div()
        .bg(WELL)
        .rounded(px(RADIUS_CONTROL))
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .opacity(DISABLED_OPACITY)
}

fn unreadable_suffix(count: usize) -> String {
    if count > 0 {
        return format!(
            " · {count} {} sin leer",
            plural(count, "archivo", "archivos")
        );
    }
    String::new()
}

fn file_count_label(review: &WorktreeSummary) -> String {
    format!(
        "{}{}",
        plural(review.files, "archivo", "archivos"),
        unreadable_suffix(review.unreadable),
    )
}

fn hero(review: &WorktreeSummary) -> Stateful<Div> {
    let repository = repository_name(&review.repository);
    row()
        .id("hero-worktree")
        .items_start()
        .h(px(HERO_HEIGHT))
        .p(px(CARD_GAP))
        .rounded(px(RADIUS_HERO))
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .bg(PANE)
        .child(
            div()
                .flex_1()
                .h_full()
                .min_w_0()
                .p(px(SPACE_XL))
                .flex()
                .flex_col()
                .gap(px(SPACE_LG))
                .child(
                    row()
                        .child(icon("branch"))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(TITLE_SIZE))
                                .child(review.branch.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(FAINT)
                                .child(repository),
                        ),
                )
                .child(
                    div()
                        .opacity(DISABLED_OPACITY)
                        .text_color(MUTED)
                        .child("Sin agente detectado"),
                )
                .child(
                    div()
                        .mt(px(SPACE_LG))
                        .text_size(px(BODY_LG_SIZE))
                        .opacity(DISABLED_OPACITY)
                        .text_color(MUTED)
                        .child("Sin porqué del agente"),
                )
                .child(
                    div()
                        .mt(px(SPACE_MD))
                        .text_size(px(CAPTION_SIZE))
                        .text_color(FAINT)
                        .opacity(DISABLED_OPACITY)
                        .font(tabular_font(FONT_UI))
                        .child(format!(
                            "0 de {} vistos{}",
                            plural(review.files, "archivo", "archivos"),
                            unreadable_suffix(review.unreadable),
                        )),
                )
                .child(div().flex_1())
                .child(
                    row()
                        .gap(px(SPACE_BASE))
                        .child(
                            button(
                                "Seguir revisando",
                                ButtonVariant::Primary,
                                "continue-review",
                            )
                            .child(primary_kbd("↵"))
                            .on_click(open_click(review.worktree.clone())),
                        )
                        .child(disabled_button("Abrir en el mapa")),
                ),
        )
        .child(
            well()
                .w(px(HERO_WELL_WIDTH))
                .max_w(relative(HERO_WELL_MAX_WIDTH))
                .h_full(),
        )
}

fn card(review: &WorktreeSummary, index: usize) -> Stateful<Div> {
    div()
        .id(("recent-card", index))
        .flex_1()
        .min_w_0()
        .p(px(SPACE_MD))
        .rounded(px(RADIUS_WINDOW))
        .border(px(HAIRLINE_WIDTH))
        .border_color(HAIRLINE)
        .bg(PANE)
        .cursor_pointer()
        .hover(|element| element.bg(FILL))
        .active(|element| element.bg(FILL_STRONG))
        .child(well().h(px(CARD_WELL_HEIGHT)).w_full())
        .child(
            row()
                .mt(px(SPACE_LG))
                .px(px(SPACE_XS))
                .child(icon("branch").size(px(ICON_SMALL)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(review.branch.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font(tabular_font(FONT_UI))
                        .text_size(px(CAPTION_SIZE))
                        .text_color(FAINT)
                        .child(elapsed_label(review.last_change)),
                ),
        )
        .child(
            row()
                .px(px(SPACE_XS))
                .mt(px(SPACE_XS))
                .text_size(px(CAPTION_SIZE))
                .text_color(FAINT)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(repository_name(&review.repository)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .opacity(DISABLED_OPACITY)
                        .child("· Sin agente detectado"),
                ),
        )
        .child(
            row()
                .px(px(SPACE_XS))
                .my(px(SPACE_XS))
                .text_size(px(CAPTION_SIZE))
                .text_color(FAINT)
                .font(tabular_font(FONT_UI))
                .child(div().min_w_0().truncate().child(file_count_label(review)))
                .child(div().flex_1())
                .child(stats(review.stats.added, review.stats.removed)),
        )
        .on_click(open_click(review.worktree.clone()))
}

pub(crate) fn changed_worktrees(view: &AstreoView) -> Vec<&WorktreeSummary> {
    let mut changed: Vec<&WorktreeSummary> = view
        .home
        .iter()
        .filter(|review| review.files > 0)
        .map(|review| review.as_ref())
        .collect();
    changed.sort_by_key(|review| {
        view.recents
            .iter()
            .position(|recent| recent.path == review.worktree)
            .unwrap_or(usize::MAX)
    });
    changed
}

pub fn render(view: &AstreoView) -> Stateful<Div> {
    let mut content = div()
        .id("inicio")
        .size_full()
        .overflow_y_scroll()
        .px(px(HOME_MARGIN))
        .pt(px(HOME_TOP))
        .pb(px(SPACE_4XL));
    let greeting = row()
        .flex_wrap()
        .gap(px(SPACE_MD))
        .text_size(px(DISPLAY_SIZE))
        .line_height(relative(DISPLAY_LINE_HEIGHT))
        .font_weight(FontWeight::SEMIBOLD)
        .child(format!("{}.", greeting(view.hour)));
    if matches!(view.screen, Screen::Inicio { loaded: false }) {
        return content.child(greeting);
    }
    let changed = changed_worktrees(view);
    let recent_changes = changed
        .iter()
        .filter(|review| {
            view.recents
                .iter()
                .any(|recent| recent.path == review.worktree)
        })
        .count();
    let subtitle = if recent_changes == 0 {
        "No hay cambios por revisar.".into()
    } else {
        format!(
            "Tienes {} por revisar.",
            plural(recent_changes, "cambio", "cambios")
        )
    };
    content = content.child(greeting.child(div().text_color(INK_DIM).child(subtitle)));
    if let Some(review) = changed.first() {
        content = content.child(div().mt(px(SPACE_4XL)).child(hero(review)));
        if changed.len() > 1 {
            content = content
                .child(
                    row()
                        .mt(px(HOME_TOP - SPACE_MD))
                        .mb(px(SPACE_XL))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(HEADING_SIZE))
                                .child("Más worktrees"),
                        )
                        .child(
                            div()
                                .font(tabular_font(FONT_UI))
                                .text_color(FAINT)
                                .child(format!("· {} con cambios", changed.len() - 1)),
                        ),
                )
                .child(
                    div()
                        .grid()
                        .grid_cols(HOME_GRID_COLUMNS)
                        .gap(px(CARD_GAP))
                        .children(
                            changed[1..]
                                .iter()
                                .enumerate()
                                .map(|(index, review)| card(review, index)),
                        ),
                );
        }
    } else {
        content = content
            .child(
                div()
                    .mt(px(SPACE_4XL))
                    .text_size(px(BODY_LG_SIZE))
                    .text_color(MUTED)
                    .child("Abre una carpeta para empezar."),
            )
            .child(row().mt(px(SPACE_3XL)).child(open_folder_button(
                ButtonVariant::Primary,
                "open-folder-home",
            )))
            .child(
                div()
                    .mt(px(SPACE_LG))
                    .text_color(FAINT)
                    .child("o arrástrala aquí"),
            );
        if !view.recents.is_empty() {
            content = content.child(div().mt(px(SPACE_4XL)).text_color(FAINT).child("Recientes"));
            for (index, recent) in view.recents.iter().enumerate() {
                content = content.child(recent_link(view, recent, ("recent", index)));
            }
        }
    }
    let unavailable: Vec<_> = view
        .unavailable_recents
        .iter()
        .filter(|(path, _)| {
            !changed.is_empty() || !view.recents.iter().any(|recent| &recent.path == path)
        })
        .collect();
    if !unavailable.is_empty() {
        content = content.child(
            div()
                .mt(px(SPACE_4XL))
                .text_color(FAINT)
                .child("No disponibles"),
        );
        for (index, (path, reason)) in unavailable.into_iter().enumerate() {
            content = content.child(worktree_link(
                view,
                ("unavailable-worktree", index),
                path.clone(),
                display_name(path),
                "folder",
                Some(format!("No disponible · {reason}")),
                None,
            ));
        }
    }
    content
}
