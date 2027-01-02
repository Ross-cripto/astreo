//! What a conversation shows while its task is going: a question with its options explained and the
//! code being written.

use astreo_engine::{CodeText, Command, Question, TaskId};
use astreo_ui::{ActiveTheme, LineChange, TextExt, code_line, sheen};
use gpui::{App, BoxShadow, Div, Entity, Hsla, Role, div, prelude::*, px};

use crate::{AppState, look, text::board as words};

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
		.when(added > 0, |it| {
			it.child(div().text_color(theme.ok_ink).child(format!("+{added}")))
		})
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
					.text_px(11.)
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
