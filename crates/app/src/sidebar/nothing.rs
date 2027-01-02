//! «Your turn» with nothing in it: says so, with what is on its way under.

use astreo_engine::{TaskState, World};
use astreo_ui::{ActiveTheme, TextExt, row_label};
use gpui::{App, Div, div, prelude::*, px, relative};

use super::rows::{Line, Row};
use crate::text::sidebar as text;

/// The card, and the tasks that are at work.
pub fn lines(world: &World) -> Vec<Line> {
	let mut lines = vec![Line {
		row: Row::NothingWaits,
		above: 10.,
	}];
	let working: Vec<_> = world
		.tasks()
		.filter(|task| matches!(task.state, TaskState::Working { .. }))
		.collect();
	if !working.is_empty() {
		lines.push(Line {
			row: Row::OnTheWayLabel,
			above: 10.,
		});
	}
	lines.extend(working.into_iter().map(|task| Line {
		row: Row::Task(task.clone()),
		above: 0.,
	}));
	lines
}

/// It takes the height that the rest leaves.
pub fn card(cx: &App) -> Div {
	let theme = cx.theme();
	let bar = |color| div().h(px(7.)).rounded(px(4.)).bg(color);
	div()
		.flex_1()
		.min_h(px(104.))
		.flex()
		.flex_col()
		.items_center()
		.justify_center()
		.rounded(px(10.))
		.border(px(1.5))
		.border_dashed()
		.border_color(theme.line_3)
		.child(
			div()
				.flex()
				.gap(px(10.))
				.w(px(190.))
				.max_w_full()
				.mb(px(18.))
				.child(
					div()
						.flex_none()
						.size(px(16.))
						.rounded_full()
						.bg(theme.fill_3),
				)
				.child(
					div()
						.flex_1()
						.pt(px(4.))
						.child(bar(theme.fill_3))
						.child(bar(theme.warn.opacity(0.45)).w(relative(0.58)).mt(px(9.))),
				),
		)
		.child(
			div()
				.text_size(px(15.))
				.line_height(px(22.))
				.weight(500.)
				.child(text::nothing_waits(cx)),
		)
}

pub fn on_the_way(cx: &App) -> Div {
	row_label(text::on_the_way(cx), cx)
}
