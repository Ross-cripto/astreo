//! The question before a guardrail lets more through, or before one brings a program that runs in
//! the tasks. Nothing changes until the person says yes.

use astreo_engine::{
	CodeText, Command, Softer,
	limits::{Check, Guardrail, Limit, Scope, Script},
};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, Tone, button, card, chip, code_text};
use gpui::{
	AnyElement, App, Div, ElementId, Entity, KeyDownEvent, Role, ScrollHandle, Window, div,
	prelude::*, px,
};

use super::{limits, pieces::edge};
use crate::{AppState, look, text::harness as text};

/// What stops holding and what starts to, with its two answers.
pub fn softer_card(softer: &Softer, state: &Entity<AppState>, cx: &App) -> Div {
	let theme = cx.theme();
	let old = softer.old.as_ref().map(|old| text::name(old, cx));
	let new = softer.new.as_ref().map(|new| text::name(new, cx));
	let (title, yes) = match (old, new) {
		(old, None) => {
			let old = old.unwrap_or_default();
			(text::take_out(&old, cx), text::yes_take_out(cx))
		}
		(None, Some(new)) => (text::add_it(&new, cx), text::yes_add(cx)),
		(Some(old), Some(new)) => {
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
	// Where it holds now or, when it is new, where it is going to.
	let scope = softer.old.as_ref().or(softer.new.as_ref());
	let everywhere = scope.is_some_and(|it| it.scope == Scope::Everywhere);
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
		.child(Changes {
			number: softer.number,
			rows: changes(softer, state, cx),
			program: softer.new.as_ref().and_then(|new| match &new.check {
				Check::Script(script) => Some(script.clone()),
				_ => None,
			}),
		})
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
	let limits = |it: &Option<Guardrail>| it.as_ref().map_or(Vec::new(), |it| it.limits().to_vec());
	// Of one that is taken out, its name already says it all.
	let whole = new.is_some();
	let mut rows = Vec::new();
	if let Some(old) = old {
		rows.extend(rules(&old.check, &limits(new), false, whole, cx));
	}
	if let Some(new) = new {
		rows.extend(rules(&new.check, &limits(old), true, whole, cx));
	}
	if let (Some(old), Some(new)) = (old, new) {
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
		// A new one shows whole, after the rows.
		Check::Script(_) if added => Vec::new(),
		Check::Script(script) => {
			let file = div().mono().small().child(script.file.clone());
			vec![changed(added, file, cx)]
		}
		Check::Ends(kind) => vec![changed(added, div().child(text::ends_with(*kind, cx)), cx)],
	}
}

/// Of the code.
const LINE: f32 = 19.;

/// What the yes is about. It takes the keyboard when it is longer than its place, to be read whole.
#[derive(IntoElement)]
struct Changes {
	number: u64,
	rows: Vec<AnyElement>,
	program: Option<Script>,
}

impl RenderOnce for Changes {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let id = ("softer", self.number);
		let scroll = window.use_keyed_state((ElementId::from(id), "scroll"), cx, |_, _| {
			ScrollHandle::new()
		});
		let scroll = scroll.read(cx).clone();
		let moves = scroll.clone();
		let name = self.program.as_ref().map(|script| script.file.clone());
		let text = self.program.as_ref().map(Script::text);
		let program = self.program.map(|script| {
			div()
				.flex_none()
				.when(!self.rows.is_empty(), |program| program.mt(px(8.)))
				.child(
					div()
						.flex()
						.flex_wrap()
						.items_baseline()
						.gap_x(px(8.))
						.mb(px(7.))
						.small()
						.text_color(theme.text_3)
						.child(div().mono().text_color(theme.text_2).child(script.file))
						.child(div().flex_1().child(text::when_it_runs(cx)))
						.child(text::lines(script.code.len(), cx)),
				)
				.child(whole(&script.code, cx))
		});
		div()
			.id(id)
			.flex()
			.flex_col()
			.gap(px(2.))
			.max_h(px(if program.is_some() { 340. } else { 240. }))
			.overflow_y_scroll()
			.track_scroll(&scroll)
			.mt(px(10.))
			.rounded(px(8.))
			.when_some(name, |changes, name| {
				changes
					.role(Role::Group)
					.aria_label(name)
					.aria_value(text.unwrap_or_default())
					.tab_index(0)
					.focus_visible(|style| style.shadow(edge(theme.accent, 2.)))
					.on_key_down(move |event: &KeyDownEvent, window, cx| {
						let page = f32::from(moves.bounds().size.height) - LINE;
						let by = match event.keystroke.key.as_str() {
							"down" => LINE,
							"up" => -LINE,
							"pagedown" | "space" => page,
							"pageup" => -page,
							_ => return,
						};
						let most = moves.max_offset().y;
						let mut at = moves.offset();
						at.y = (at.y - px(by)).clamp(-most, px(0.));
						moves.set_offset(at);
						cx.stop_propagation();
						window.refresh();
					})
			})
			.children(self.rows)
			.children(program)
	}
}

/// The code without anything out of sight: a long line goes on below, and its number says that it
/// is the same one.
fn whole(lines: &[CodeText], cx: &App) -> Div {
	let theme = cx.theme();
	let lines = lines.iter().enumerate().map(|(at, line)| {
		let (text, tokens) = look::code(line);
		div()
			.flex()
			.gap(px(12.))
			.child(
				div()
					.flex_none()
					.w(px(24.))
					.text_right()
					.text_color(theme.text_3)
					.child((at + 1).to_string()),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.min_h(px(LINE))
					.child(code_text(text, &tokens, cx)),
			)
	});
	div()
		.rounded(px(8.))
		.bg(theme.pane)
		.shadow(edge(theme.line_1, 1.))
		.py(px(10.))
		.pl(px(6.))
		.pr(px(13.))
		.mono()
		.type_size(12., LINE)
		.children(lines)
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
