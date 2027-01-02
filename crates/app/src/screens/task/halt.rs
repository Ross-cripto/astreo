//! What is in the way of the agent of a task, in a line over the writer.

use astreo_engine::{
	Agent, Cap, Command, Desk, GitError, Halt, TaskId, WriterState,
	agent::{Now, Trouble},
};
use astreo_ui::{ActiveTheme, IconName, TextExt, button, card, icon};
use gpui::{App, Div, Entity, div, prelude::*, px};

use crate::{
	AppState, Layer, look,
	state::SettingsPage,
	text::{
		board::waits_for_place,
		halt::{self as text, Said},
	},
};

pub fn is_at_work(desk: &Desk) -> bool {
	desk.waits
		|| desk.visit.is_some()
		|| matches!(
			desk.now,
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
	if desk.waits {
		let row = card(cx)
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(44.))
			.px(px(14.));
		return Some(
			row.child(icon(IconName::Clock).color(theme.text_3))
				.child(waits_for_place(cx)),
		);
	}
	let Said {
		what,
		detail,
		again,
	} = match (&desk.halt, &desk.now) {
		(Some(Halt::Cap(cap)), _) => {
			let state = state.read(cx);
			text::say_cap(cap, name, state.settings.caps.goes_on, state.now, cx)
		}
		(Some(halt), _) => text::say_halt(halt, name, state.read(cx).now, cx),
		(None, Now::Idle { trouble: Some(it) } | Now::Gone { trouble: Some(it) }) => {
			text::say_trouble(it, name, state.read(cx).now, cx)
		}
		(None, Now::Idle { trouble: None } | Now::Gone { trouble: None }) if desk.unsent > 0 => {
			text::say_unsent(name, cx)
		}
		(None, Now::Gone { trouble: None }) if desk.is_half_seen && desk.visit.is_none() => {
			text::say_half_seen(cx)
		}
		_ => return None,
	};
	let is_signed_out = desk.halt.is_none()
		&& matches!(
			&desk.now,
			Now::Idle {
				trouble: Some(Trouble::SignedOut)
			} | Now::Gone {
				trouble: Some(Trouble::SignedOut)
			}
		);
	let writers = &state.read(cx).writers;
	let writer = (writers.iter()).find(|writer| is_signed_out && writer.agent == agent);
	let (detail, again, command) = match writer.map(|writer| &writer.state) {
		Some(WriterState::SigningIn) => (
			Some(text::waiting(cx).to_owned()),
			Some(text::stop_waiting(cx)),
			Command::StopSigningIn(agent),
		),
		Some(WriterState::SignedOut { tried: true }) => (
			Some(text::not_signed_in(cx).to_owned()),
			again,
			Command::SignIn(agent),
		),
		_ if is_signed_out => (detail, again, Command::SignIn(agent)),
		_ if matches!(
			desk.halt,
			Some(Halt::Copy(GitError::NotARepository | GitError::NoCommits))
		) =>
		{
			let project = state.read(cx).world.task(task)?.project;
			(detail, again, Command::BeginGit(project))
		}
		_ => (detail, again, Command::Retry(task)),
	};
	// Until it renews only the limit can be changed.
	let by_limit = matches!(
		&desk.halt,
		Some(Halt::Cap(Cap::Account { used_up: false, .. }))
	) && state.read(cx).is_stopped(agent);
	let again = if by_limit {
		Some(text::change_it(cx))
	} else {
		again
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
					.on_click(move |_, _, cx| {
						state.update(cx, |state, cx| {
							if by_limit {
								state.show_layer(Some(Layer::Settings(SettingsPage::Limits)), cx);
							} else {
								state.send(command.clone());
							}
						});
					})
			})),
	)
}
