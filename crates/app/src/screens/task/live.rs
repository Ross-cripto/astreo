//! What a conversation shows while its task is going: the plan that waits, a question with its
//! options explained and the code being written.

use astreo_engine::{BoardCommand, CodeText, Command, Proposal, Question, TaskId};
use astreo_ui::{
	ActiveTheme, ButtonKind, IconName, LineChange, TextExt, Tone, button, card, chip, code_line,
	icon, piece, rich, sheen,
};
use gpui::{App, BoxShadow, Div, Entity, Hsla, Role, div, prelude::*, px};

use crate::{AppState, Screen, look, text::board as words, text::task as text};

/// A line of one pixel around a box, inside or outside it.
fn ring(color: Hsla, inside: bool) -> Vec<BoxShadow> {
	let shadow = BoxShadow::new(px(0.), px(0.), color).spread_radius(px(1.));
	vec![if inside { shadow.inset() } else { shadow }]
}

/// The mark of the step of a plan that is being done.
pub fn current_ring(cx: &App) -> Div {
	let color = cx.theme().text_1.opacity(0.88);
	div()
		.flex_none()
		.flex()
		.items_center()
		.justify_center()
		.size(px(14.))
		.rounded_full()
		.border(px(1.4))
		.border_color(color)
		.child(div().size(px(3.)).rounded_full().bg(color))
}

/// How much of a file is written, while it is.
pub fn writing(added: usize, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.items_center()
		.gap(px(8.))
		.child(div().text_color(theme.ok_ink).child(format!("+{added}")))
		.child(sheen(
			div().text_color(theme.text_3).child(words::writing(cx)),
		))
}

/// The last lines written, as they come.
pub fn written(lines: &[(u32, CodeText)], cx: &App) -> Div {
	// The line goes outside without a shadow, which would show through the tinted rows.
	div()
		.m(px(-1.))
		.border_1()
		.border_color(cx.theme().line_1)
		.rounded(px(9.))
		.overflow_hidden()
		.children(lines.iter().map(|(number, line)| {
			let (text, tokens) = look::code(line);
			code_line(*number, text, tokens)
				.change(LineChange::Added, [])
				.height(20.)
		}))
}

/// A plan, and what the person can say to it while it waits. `beside` is for the panes side by
/// side, from where the conversation can be opened to ask for a change.
pub fn proposal(
	task: TaskId,
	proposal: &Proposal,
	beside: bool,
	state: &Entity<AppState>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let head = div()
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(34.))
		.px(px(12.))
		.child(icon(IconName::Tasks).color(theme.text_3))
		.child(div().weight(600.).child(text::plan(cx)))
		.child(
			div()
				.text_size(px(12.))
				.text_color(theme.text_3)
				.child(words::about_files(proposal.files, cx)),
		)
		.children(
			proposal
				.reason
				.clone()
				.map(|reason| div().ml_auto().child(chip(reason, Tone::Warning, cx))),
		);
	let line = || div().border_t_1().border_color(theme.line_1);
	let steps = proposal.steps.iter().enumerate().map(|(index, step)| {
		line()
			.flex()
			.gap(px(10.))
			.px(px(12.))
			// Half a pixel up, where a browser puts the baseline of these two lines.
			.pt(px(6.5))
			.pb(px(7.5))
			.child(
				div()
					.flex_none()
					.w(px(14.))
					.pt(px(1.))
					.type_size(13., 16.)
					.tabular()
					.text_color(theme.text_3)
					.child((index + 1).to_string()),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(div().type_size(13., 17.).child(step.text.clone()))
					.child(
						div()
							.mt(px(1.))
							.type_size(12., 15.)
							.text_color(theme.text_3)
							.child(step.detail.clone()),
					),
			)
	});
	let plan = card(cx)
		.rounded(px(10.))
		.child(head)
		.children(steps)
		.children(proposal.untouched.clone().map(|untouched| {
			line()
				.px(px(12.))
				.py(px(8.))
				.type_size(13., 19.)
				.text_color(theme.text_2)
				.child(rich([
					piece(format!("{} ", words::leaves_alone(cx))).color(theme.text_3),
					piece(untouched),
				]))
		}));
	let decide = |approve| {
		let state = state.clone();
		move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| {
			let command = BoardCommand::Decide { task, approve };
			state.read(cx).send(Command::Board(command));
		}
	};
	let buttons = proposal.approved.is_none().then(|| {
		let open = state.clone();
		div()
			.flex()
			.flex_wrap()
			.gap(px(6.))
			.mt(px(13.))
			.pb(px(12.))
			.child(
				button("approve", words::approve(cx))
					.kind(ButtonKind::Main)
					.height(28.)
					.key("⏎")
					.on_click(decide(true)),
			)
			.when(beside, |buttons| {
				buttons.child(
					button("ask-change", words::ask_change(cx))
						.height(28.)
						.on_click(move |_, _, cx| {
							open.update(cx, |state, cx| state.open(Screen::Task(task), cx));
						}),
				)
			})
			.child(
				button("not-now", words::not_now(cx))
					.kind(ButtonKind::Bare)
					.height(28.)
					.on_click(decide(false)),
			)
	});
	div().child(plan).children(buttons)
}

/// A question whose options say what each one means, one under another.
pub fn options(
	task: TaskId,
	question: &Question,
	chosen: usize,
	state: &Entity<AppState>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let said = div()
		.max_w(px(620.))
		.type_size(14., 21.)
		.text_pretty()
		.child(question.text.clone());
	if let Some(answer) = &question.answer {
		return div().child(said).child(
			div()
				.mt(px(10.))
				.text_color(theme.text_2)
				.child(answer.clone()),
		);
	}
	let id = question.id;
	let options = question.options.iter().enumerate().map(|(index, option)| {
		let on = index == chosen;
		let (state, answer) = (state.clone(), option.clone());
		div()
			.id(("option", index))
			.role(Role::Button)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(10.))
			.w_full()
			.px(px(12.))
			.pt(px(7.5))
			.pb(px(8.5))
			.rounded(px(8.))
			.bg(if on { theme.accent_soft } else { theme.fill_1 })
			.shadow(ring(if on { theme.accent } else { theme.line_1 }, true))
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.justify_center()
					.size(px(18.))
					.rounded(px(5.))
					.bg(theme.fill_2)
					.text_size(px(11.))
					.text_color(theme.text_2)
					.child((index + 1).to_string()),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(div().type_size(13., 17.).child(option.clone()))
					.children(question.details.get(index).map(|detail| {
						div()
							.mt(px(1.))
							.type_size(12., 15.)
							.text_color(theme.text_3)
							.child(detail.clone())
					})),
			)
			.on_click(move |_, _, cx| {
				state.read(cx).send(Command::Answer {
					task,
					question: id,
					text: answer.clone(),
				});
			})
	});
	div().child(said).child(
		div()
			.flex()
			.flex_col()
			.gap(px(6.))
			.mt(px(13.))
			.pb(px(12.))
			.children(options),
	)
}
