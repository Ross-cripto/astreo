//! What is in the way of the agent of a task, in a line over the writer.

use astreo_engine::{Agent, Command, Desk, TaskId, agent::Now};
use astreo_ui::{ActiveTheme, IconName, TextExt, button, card, icon};
use gpui::{App, Div, Entity, div, prelude::*, px};

use crate::{
	AppState, look,
	text::halt::{self as text, Said},
};

pub fn is_at_work(now: &Now) -> bool {
	matches!(
		now,
		Now::Starting | Now::Working { .. } | Now::Asking | Now::Stopping
	)
}

pub fn row(
	task: TaskId,
	agent: Agent,
	desk: &Desk,
	state: &Entity<AppState>,
	cx: &App,
) -> Option<Div> {
	let theme = cx.theme();
	let name = look::agent_name(agent);
	let Said {
		what,
		detail,
		again,
	} = match (&desk.halt, &desk.now) {
		(Some(halt), _) => text::say_halt(halt, name, cx),
		(None, Now::Idle { trouble: Some(it) } | Now::Gone { trouble: Some(it) }) => {
			text::say_trouble(it, name, state.read(cx).now, cx)
		}
		_ => return None,
	};
	let state = state.clone();
	Some(
		card(cx)
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(44.))
			.pl(px(14.))
			.pr(px(8.))
			.child(icon(IconName::Warning).color(theme.warn_ink))
			.child(div().flex_none().weight(600.).child(what))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.children(detail),
			)
			.children(again.map(|again| {
				button("again", again)
					.height(28.)
					.on_click(move |_, _, cx| state.read(cx).send(Command::Retry(task)))
			})),
	)
}
