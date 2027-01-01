//! What the agent left to remember, in a quiet line where it did it.

use astreo_engine::{
	LineId,
	bots::{BotCommand, Fate, Memory},
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconButton, IconName, TextExt, icon, icon_button,
};
use gpui::{App, Div, Entity, Window, div, prelude::*, px, rems};

use crate::{
	AppState, Layer,
	state::SettingsPage,
	text::{settings as words, task as text},
};

const LINE: &str = "remembered";

pub(super) fn remembered(
	index: usize,
	line: LineId,
	what: &str,
	state: &Entity<AppState>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let memory = &state.read(cx).memory;
	let fate = memory.fate(line, what);
	let button = |id: &'static str, glyph, name: &'static str| {
		icon_button((id, index), glyph, name)
			.size(22., 12.)
			.radius(6.)
			.hint(HintSide::Above, HintAlign::Right)
	};
	let sends = |command: fn(LineId) -> BotCommand, id: LineId| {
		let state = state.clone();
		move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
			state.read(cx).send_bots(command(id));
		}
	};
	let buttons: Vec<IconButton> = match fate {
		Fate::Waits(proposal) => vec![
			button("discard", IconName::Close, words::discard(cx))
				.on_click(answers(proposal, false, state)),
			button("keep", IconName::Check, words::keep_it(cx))
				.color(theme.ok)
				.over(theme.ok_gutter)
				.on_click(answers(proposal, true, state)),
		],
		Fate::Kept(Some(change)) => {
			let undo = button("undo", IconName::Undo, words::undo(cx));
			let before = before(memory, change);
			let undo = undo.when_some(before, |undo, before| {
				undo.note(words::said_before(&before, cx))
			});
			vec![undo.on_click(sends(BotCommand::Undo, change))]
		}
		Fate::Kept(None) | Fate::Changed | Fate::Forgotten => Vec::new(),
	};
	let says = match fate {
		Fate::Waits(_) => text::wants_to_remember(cx),
		_ => words::remembers(cx),
	};
	let waits = matches!(fate, Fate::Waits(_));
	let buttons = (!buttons.is_empty()).then(|| {
		div()
			.flex_none()
			.flex()
			.my(px(-2.))
			.when(!waits, |it| {
				it.opacity(0.).group_hover(LINE, |it| it.opacity(1.))
			})
			.children(buttons)
	});
	div()
		.group(LINE)
		.flex()
		.items_start()
		.gap(px(6.))
		.type_size(12., 18.)
		.text_color(theme.text_3)
		.child(div().flex_none().child(says))
		.child(
			div()
				.flex_none()
				.h(rems(18. / 16.))
				.mr(px(-1.))
				.flex()
				.items_center()
				.text_color(theme.text_2)
				.child(icon(IconName::Note).size(13.)),
		)
		.child(
			div()
				.min_w_0()
				.map(|it| match fate {
					Fate::Forgotten => it.line_through(),
					_ => it.text_color(theme.text_2),
				})
				.child(what.to_owned()),
		)
		.children(buttons)
}

fn before(memory: &Memory, change: LineId) -> Option<String> {
	let change = memory.changes.iter().find(|it| it.id == change)?;
	Some(change.before.as_ref()?.text.clone())
}

fn answers(
	id: LineId,
	yes: bool,
	state: &Entity<AppState>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
	let state = state.clone();
	move |_, _, cx| {
		let now = state.read(cx);
		let mut proposed = now.memory.proposed.iter();
		let Some(proposal) = proposed.find(|it| it.id == id).cloned() else {
			return;
		};
		if yes && now.memory.can_take(&proposal).is_err() {
			// There the person sees what there is, and can make room for it.
			let page = Layer::Settings(SettingsPage::Memory);
			state.update(cx, |state, cx| state.show_layer(Some(page), cx));
			return;
		}
		now.send_bots(BotCommand::AnswerProposal {
			proposal: id,
			yes,
			text: proposal.text.clone(),
		});
	}
}
