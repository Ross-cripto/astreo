//! Every guardrail of a project, by kind.

use astreo_engine::limits::{Area, Guardrail, Harness};
use astreo_ui::{ActiveTheme, TextExt, arrow, icon};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

use super::{
	HarnessScreen, Page,
	front::hash,
	pieces::{area_icon, edge, new_dot, row, row_end, row_start, rows, summary},
};
use crate::text::harness as text;

impl HarnessScreen {
	pub(super) fn all(&self, harness: &Harness, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let kinds = Area::ALL
			.into_iter()
			.map(|area| (area, harness.in_area(area).collect::<Vec<_>>()))
			.filter(|(_, guardrails)| !guardrails.is_empty())
			.map(|(area, guardrails)| self.kind_of_all(area, &guardrails, cx))
			.collect::<Vec<_>>();
		div()
			.id("harness-all")
			.size_full()
			.overflow_y_scroll()
			.track_scroll(&self.all_scroll)
			.pt(px(16.))
			.px(px(20.))
			.pb(px(20.))
			.child(
				div()
					.flex()
					.items_baseline()
					.gap(px(9.))
					.mb(px(14.))
					.child(
						div()
							.id("title")
							.role(Role::Heading)
							.type_size(18., 26.)
							.weight(600.)
							.child(text::guardrails(cx)),
					)
					.child(
						div()
							.relative()
							.top(px(-3.5))
							.tabular()
							.text_color(theme.text_3)
							.child(harness.guardrails.len().to_string()),
					),
			)
			.child(rows(kinds, cx))
	}

	fn kind_of_all(&self, area: Area, guardrails: &[&Guardrail], cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let open = self.open_kinds.contains(&area);
		let name = text::area(area, cx);
		let new = guardrails.iter().any(|guardrail| guardrail.new);
		let head = row(("kind", area as usize), name, cx)
			.aria_expanded(open)
			.child(row_start(
				icon(area_icon(area)).size(16.).color(theme.text_2),
			))
			.child(div().min_w_0().truncate().weight(500.).child(name))
			.when(new && !open, |row| row.child(new_dot(cx)))
			.child(
				row_end()
					.text_color(theme.text_3)
					.child(div().tabular().child(guardrails.len().to_string()))
					.child(arrow(("kind-arrow", area as usize), open, 12.)),
			)
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.open_kinds.remove(&area) {
					this.open_kinds.insert(area);
				}
				cx.notify();
			}));
		div().child(head).when(open, |kind| {
			kind.child(
				div().pb(px(10.)).children(
					guardrails
						.iter()
						.map(|guardrail| self.short_row(guardrail, cx))
						.collect::<Vec<_>>(),
				),
			)
		})
	}

	fn short_row(&self, guardrail: &Guardrail, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let name = text::name(guardrail, cx);
		let page = Page::Kind {
			area: guardrail.area,
			from: Some(guardrail.id.clone()),
		};
		div()
			.id(("rule", hash(&guardrail.id.0)))
			.role(Role::Button)
			.aria_label(name.clone())
			.tab_index(0)
			.w_full()
			.flex()
			.items_center()
			.gap(px(9.))
			.h(px(36.))
			.pl(px(48.))
			.pr(px(36.))
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.shadow(edge(theme.accent, 2.)))
			.child(div().min_w_0().truncate().child(name))
			.when(guardrail.new, |row| row.child(new_dot(cx)))
			.child(row_end().children(summary(guardrail, cx)))
			.on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
	}
}
