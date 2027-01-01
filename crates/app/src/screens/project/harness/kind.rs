//! The guardrails of one kind, each with what makes it hold: nothing of a rule stays hidden.

use astreo_engine::{
	CodeText,
	limits::{Area, Check, Guardrail, Harness},
};
use astreo_ui::{ActiveTheme, IconName, MONO, TextExt, arrow, card, code_text, icon};
use gpui::{AnyElement, App, Context, Div, Role, Stateful, div, prelude::*, px};

use super::{
	HarnessScreen,
	front::hash,
	limits,
	pieces::{area_icon, edge, new_dot, note},
	show,
};
use crate::{look, text::harness as text};

/// How many lines of a script show before it is opened.
const FEW_LINES: usize = 14;

impl HarnessScreen {
	pub(super) fn kind(
		&self,
		harness: &Harness,
		area: Area,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		let guardrails: Vec<&Guardrail> = harness.in_area(area).collect();
		let title = div()
			.flex()
			.items_center()
			.gap(px(10.))
			.mx(px(6.))
			.mb(px(14.))
			.child(icon(area_icon(area)).size(17.).color(theme.text_2))
			.child(
				div()
					.id("title")
					.role(Role::Heading)
					.type_size(18., 24.)
					.weight(600.)
					.child(text::area(area, cx)),
			)
			.child(
				div()
					.tabular()
					.text_color(theme.text_3)
					.child(guardrails.len().to_string()),
			);
		div()
			.id("harness-kind")
			.size_full()
			.overflow_y_scroll()
			.track_scroll(&self.kind_scroll)
			.pt(px(16.))
			.px(px(14.))
			.pb(px(14.))
			.child(title)
			.children(
				guardrails
					.into_iter()
					.map(|guardrail| self.rule(guardrail, cx))
					.collect::<Vec<_>>(),
			)
	}

	fn rule(&self, guardrail: &Guardrail, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let open = self.open_rules.contains(&guardrail.id);
		let lit = self.came_from(&guardrail.id);
		let name = text::name(guardrail, cx);
		let id = hash(&guardrail.id.0);
		let file = match &guardrail.check {
			Check::Script(script) => Some(
				div()
					.font_family(MONO)
					.type_size(12., 16.)
					.text_color(theme.text_3)
					.child(script.file.clone()),
			),
			_ => None,
		};
		let opens = opens(guardrail);
		let head = div()
			.id(("rule", id))
			.flex()
			.items_center()
			.gap(px(9.))
			.h(px(42.))
			.pl(px(14.))
			.pr(px(if opens { 12. } else { 14. }))
			.rounded(px(12.))
			.child(
				div()
					.min_w_0()
					.truncate()
					.type_size(14., 20.)
					.weight(600.)
					.child(name.clone()),
			)
			.when(guardrail.new, |head| head.child(new_dot(cx)))
			.child(
				div()
					.ml_auto()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(9.))
					.text_color(theme.text_3)
					.children(guardrail.now.clone().map(|now| note(now, cx)))
					.children(file)
					.when(opens, |end| end.child(arrow(("rule-arrow", id), open, 11.))),
			)
			.when(opens, |head| {
				let guardrail = guardrail.id.clone();
				head.role(Role::Button)
					.aria_label(name)
					.aria_expanded(open)
					.tab_index(0)
					.focus_visible(|style| style.shadow(edge(theme.accent, 2.)))
					.on_click(cx.listener(move |this, _, _, cx| {
						if !this.open_rules.remove(&guardrail) {
							this.open_rules.insert(guardrail.clone());
						}
						cx.notify();
					}))
			});
		card(cx)
			.mt(px(10.))
			.overflow_hidden()
			.when(lit, |card| card.shadow(edge(theme.accent, 1.5)))
			.child(head)
			.children(body(guardrail, id, open, cx))
	}
}

/// Whether there is more of a guardrail than what its card shows while it is closed.
fn opens(guardrail: &Guardrail) -> bool {
	match &guardrail.check {
		Check::Script(script) => guardrail.show.is_some() || script.code.len() > FEW_LINES,
		Check::Limits(limits) => limits.iter().any(limits::is_long),
		Check::Ends(_) => false,
	}
}

fn body(guardrail: &Guardrail, id: u64, open: bool, cx: &App) -> Vec<AnyElement> {
	let drawn = guardrail.show.as_ref().map(|show| {
		div()
			.pt(px(2.))
			.px(px(14.))
			.pb(px(14.))
			.child(show::drawing(show, cx))
			.into_any_element()
	});
	let rule = match &guardrail.check {
		Check::Script(script) => {
			let lines = match (open, &drawn) {
				(true, _) => &script.code[..],
				(false, Some(_)) => &[],
				(false, None) => &script.code[..script.code.len().min(FEW_LINES)],
			};
			(!lines.is_empty()).then(|| {
				code(lines, id, cx)
					.mb(px(if drawn.is_some() { 12. } else { 14. }))
					.into_any_element()
			})
		}
		Check::Limits(limits) => Some(
			div()
				.flex()
				.flex_col()
				.gap(px(10.))
				.pt(px(2.))
				.px(px(14.))
				.pb(px(14.))
				.children(
					limits
						.iter()
						.map(|limit| limits::limit_row(limit, open, cx)),
				)
				.into_any_element(),
		),
		Check::Ends(kind) => Some(
			div()
				.flex()
				.items_center()
				.gap(px(10.))
				.pt(px(2.))
				.px(px(14.))
				.pb(px(14.))
				.type_size(13., 20.)
				.child(icon(IconName::Terminal).color(cx.theme().text_3))
				.child(text::ends_with(*kind, cx))
				.into_any_element(),
		),
	};
	rule.into_iter().chain(drawn).collect()
}

/// The code of a script. What is wider than the card is reached by scrolling.
fn code(lines: &[CodeText], id: u64, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.mx(px(14.))
		.rounded(px(8.))
		.bg(theme.pane)
		.shadow(edge(theme.line_1, 1.))
		.child(
			div()
				.id(("code", id))
				.overflow_x_scroll()
				.py(px(10.))
				.px(px(13.))
				.font_family(MONO)
				.type_size(12., 19.)
				.whitespace_nowrap()
				.children(lines.iter().map(|line| {
					let (text, tokens) = look::code(line);
					div().h(px(19.)).child(code_text(text, &tokens, cx))
				})),
		)
}
