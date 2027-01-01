//! The question before a guardrail lets more through. Nothing changes until the person says yes.

use astreo_engine::{
	Command, Softer,
	limits::{Check, Guardrail, Limit, Scope},
};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, Tone, button, card, chip};
use gpui::{AnyElement, App, Div, Entity, div, prelude::*, px};

use super::{limits, pieces::edge};
use crate::{AppState, text::harness as text};

/// What stops holding and what starts to, with its two answers.
pub fn softer_card(softer: &Softer, state: &Entity<AppState>, cx: &App) -> Div {
	let theme = cx.theme();
	let old = text::name(&softer.old, cx);
	let (title, yes) = match &softer.new {
		None => (text::take_out(&old, cx), text::yes_take_out(cx)),
		Some(new) => {
			let new = text::name(new, cx);
			let title = if new == old {
				text::change_it(&old, cx)
			} else {
				text::change_for(&old, &new, cx)
			};
			(title, text::yes_change(cx))
		}
	};
	let answer = |yes: bool| {
		let (state, number) = (state.clone(), softer.number);
		move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| {
			state.read(cx).send(Command::AnswerSofter { number, yes });
		}
	};
	let everywhere = softer.old.scope == Scope::Everywhere;
	card(cx)
		.flex_none()
		.shadow(edge(theme.warn.opacity(0.5), 1.))
		.pt(px(12.))
		.px(px(14.))
		.pb(px(12.))
		.child(
			div()
				.flex()
				.flex_wrap()
				.items_center()
				.gap_x(px(9.))
				.gap_y(px(4.))
				.type_size(14., 20.)
				.child(div().max_w_full().weight(600.).text_pretty().child(title))
				.when(everywhere, |title| {
					title.child(chip(text::everywhere(cx), Tone::Warning, cx))
				}),
		)
		.child(
			div()
				.id(("softer", softer.number))
				.flex()
				.flex_col()
				.gap(px(2.))
				.max_h(px(240.))
				.overflow_y_scroll()
				.mt(px(10.))
				.children(changes(softer, state, cx)),
		)
		.child(
			div()
				.flex()
				.justify_end()
				.gap(px(6.))
				.mt(px(12.))
				.child(
					button(("softer-no", softer.number), text::no(cx))
						.height(28.)
						.on_click(answer(false)),
				)
				.child(
					button(("softer-yes", softer.number), yes)
						.kind(ButtonKind::Main)
						.height(28.)
						.on_click(answer(true)),
				),
		)
}

fn changes(softer: &Softer, state: &Entity<AppState>, cx: &App) -> Vec<AnyElement> {
	let Softer { old, new, .. } = softer;
	let others = new.as_ref().map_or(&[][..], Guardrail::limits);
	// Of one that is taken out, its name already says it all.
	let whole = new.is_some();
	let mut rows = rules(&old.check, others, false, whole, cx);
	if let Some(new) = new {
		rows.extend(rules(&new.check, old.limits(), true, whole, cx));
		if old.scope != new.scope {
			let scope = |guardrail: &Guardrail| match guardrail.scope {
				Scope::Everywhere => text::everywhere(cx).to_owned(),
				Scope::Project(project) => {
					let world = &state.read(cx).world;
					let name = world.project(project).map(|project| project.name.clone());
					text::only_in(&name.unwrap_or_default(), cx)
				}
			};
			rows.push(changed(false, div().child(scope(old)), cx));
			rows.push(changed(true, div().child(scope(new)), cx));
		}
	}
	rows
}

/// What a check has that the limits of the other one don't.
fn rules(check: &Check, others: &[Limit], added: bool, whole: bool, cx: &App) -> Vec<AnyElement> {
	match check {
		Check::Limits(own) => own
			.iter()
			.filter_map(|limit| limits::missing(limit, others))
			.map(|limit| changed(added, limits::limit_row(&limit, whole, cx), cx))
			.collect(),
		Check::Script(script) => {
			let file = div().mono().text_size(px(12.)).child(script.file.clone());
			vec![changed(added, file, cx)]
		}
		Check::Ends(kind) => vec![changed(added, div().child(text::ends_with(*kind, cx)), cx)],
	}
}

fn changed(added: bool, what: Div, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let (sign, ink, ground) = if added {
		("+", theme.ok_ink, theme.ok_line)
	} else {
		("−", theme.bad_ink, theme.bad_line)
	};
	div()
		.flex_none()
		.flex()
		.gap(px(8.))
		.px(px(8.))
		.py(px(4.))
		.rounded(px(6.))
		.bg(ground)
		.type_size(13., 20.)
		.child(div().flex_none().w(px(9.)).text_color(ink).child(sign))
		.child(what.flex_1().min_w_0())
		.into_any_element()
}
