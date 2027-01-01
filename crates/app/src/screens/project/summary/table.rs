//! The same as the charts, in figures.

use std::{rc::Rc, sync::Arc};

use astreo_engine::project::{DayTotals, Summary};
use astreo_ui::{ActiveTheme, TextExt};
use gpui::{
	AnyElement, App, Div, Hsla, Role, SharedString, UniformListScrollHandle, div, prelude::*, px,
	uniform_list,
};

use crate::{look, text::project as text};

/// The days in which something happened, the last one first.
pub fn table(summary: &Arc<Summary>, scroll: &UniformListScrollHandle, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let days: Rc<Vec<usize>> = Rc::new(
		summary
			.days
			.iter()
			.enumerate()
			.rev()
			.filter(|(_, day)| !day.tokens.is_empty() || day.added + day.removed > 0)
			.map(|(ix, _)| ix)
			.collect(),
	);
	if days.is_empty() {
		return div()
			.flex_1()
			.flex()
			.items_center()
			.justify_center()
			.text_color(theme.text_3)
			.child(text::nothing_these_days(cx))
			.into_any_element();
	}
	// With one agent, the total would say the same again.
	let several = summary.tokens.len() > 1;
	let heads = summary
		.tokens
		.iter()
		.map(|used| look::agent_name(used.agent))
		.chain(several.then(|| text::total(cx)))
		.chain(summary.no_lines.is_none().then(|| text::added(cx)))
		.chain(summary.no_lines.is_none().then(|| text::removed(cx)))
		.map(|name| figure(name, theme.text_3));
	let head = row()
		.h(px(33.))
		.mx(px(24.))
		.text_size(px(12.))
		.text_color(theme.text_3)
		.child(div().flex_1().child(text::day(cx)))
		.children(heads);
	let count = days.len();
	let shown = summary.clone();
	let rows = uniform_list("days", count, move |range, _, cx| {
		range
			.map(|ix| {
				let day = &shown.days[days[ix]];
				div()
					.w_full()
					.px(px(24.))
					.child(day_row(&shown, day, several, cx))
			})
			.collect()
	})
	.track_scroll(scroll)
	.flex_1()
	.min_h_0();
	div()
		.id("table")
		.role(Role::Table)
		.aria_label(text::tokens_spent(cx))
		.flex_1()
		.min_h_0()
		.flex()
		.flex_col()
		.child(head)
		.child(rows)
		.into_any_element()
}

fn day_row(summary: &Summary, day: &DayTotals, several: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let tokens = |count: u64, strong: bool| {
		let color = match count {
			0 => theme.text_3,
			_ if strong => theme.text_1,
			_ => theme.text_2,
		};
		figure(text::tokens(count, cx), color)
	};
	let of = |agent| {
		let used = day.tokens.iter().find(|used| used.agent == agent);
		used.map_or(0, |used| used.tokens)
	};
	let all = day.tokens.iter().map(|used| used.tokens).sum();
	let lines = summary.no_lines.is_none().then(|| {
		let lines = |sign: char, count: u64, color: Hsla| match count {
			0 => figure("0", theme.text_3),
			_ => figure(format!("{sign}{}", text::grouped(count, cx)), color),
		};
		[
			lines('+', day.added, theme.ok_ink),
			lines('−', day.removed, theme.bad_ink),
		]
	});
	row()
		.h(px(33.))
		.border_t_1()
		.border_color(theme.line_1)
		.child(
			div()
				.flex_1()
				.min_w_0()
				.truncate()
				.child(text::full_day(day.day, cx)),
		)
		.children(
			summary
				.tokens
				.iter()
				.map(|used| tokens(of(used.agent), !several)),
		)
		.children(several.then(|| tokens(all, true)))
		.children(lines.into_iter().flatten())
}

fn row() -> Div {
	div().flex_none().flex().items_center().gap(px(12.))
}

fn figure(value: impl Into<SharedString>, color: Hsla) -> Div {
	div()
		.flex_none()
		.flex()
		.justify_end()
		.w(px(76.))
		.tabular()
		.whitespace_nowrap()
		.text_color(color)
		.child(value.into())
}
