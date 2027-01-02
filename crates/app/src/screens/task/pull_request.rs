//! The line over the writer that takes a task to its pull request and tells how that one does.

use astreo_engine::{
	Command, Opened, Pull, PullCommand, PullStep, Ready, TaskId, Waits,
	forge::{self, CheckState, Decision, PullRequest},
};
use astreo_ui::{
	ActiveTheme, Button, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, card, counts,
	icon, icon_button,
};
use gpui::{
	App, Div, Entity, FocusHandle, Hsla, Role, SharedString, Stateful, div, prelude::*, px,
};

use super::chat::{Chat, ChatEvent};
use crate::{
	AppState,
	text::{
		project,
		pull_request::{self as text, Fix, Said},
		task,
	},
};

/// What is known of the task to draw its line.
pub struct Line<'a> {
	pub task: TaskId,
	pub branch: &'a str,
	pub ready: Option<Ready>,
	pub pull: &'a Pull,
	/// The agent is writing in the copy.
	pub at_work: bool,
	/// It goes to a project of others, who are the ones that merge it.
	pub of_others: bool,
	/// Of the button that sends it.
	pub focus: &'a FocusHandle,
}

impl Line<'_> {
	/// Whether there is something to send: the first time, or what came after.
	fn can_send(&self) -> bool {
		self.ready.is_some() && !self.at_work && (self.pull.opened.is_none() || self.pull.unsent)
	}
}

/// None when there is nothing to send and no pull request.
pub fn row(line: &Line, state: &Entity<AppState>, chat: &Entity<Chat>, cx: &App) -> Option<Div> {
	let Line {
		task,
		branch,
		ready,
		pull,
		at_work,
		of_others,
		focus,
	} = *line;
	let trouble = pull
		.trouble
		.as_ref()
		.map(|trouble| (text::say_trouble(trouble, branch, cx), false))
		.or_else(|| {
			let unread = pull.unread.as_ref()?;
			Some((text::say_forge(unread, branch, cx), true))
		});
	if ready.is_none() && pull.opened.is_none() && pull.step.is_none() && trouble.is_none() {
		return None;
	}
	let bar = card(cx)
		.flex()
		.items_center()
		.gap(px(2.))
		.min_h(px(44.))
		.py(px(7.))
		.pl(px(6.))
		.pr(px(8.));
	let outside = pull.opened.as_ref().map(|opened| outside(&opened.url, cx));

	if let Some((said, reading)) = trouble
		&& pull.step.is_none()
	{
		return Some(
			bar.child(troubled(said, reading, task, state, cx))
				.children(outside),
		);
	}

	let read = pull.opened.as_ref().and_then(|it| it.read.as_deref());
	let mut waits = read.map(Waits::of).unwrap_or_default();
	waits.mergeable &= !of_others;
	let is_open = pull
		.opened
		.as_ref()
		.is_none_or(|it| matches!(it.state, forge::State::Open | forge::State::Draft));
	let send = line.can_send();

	// They count from where the task started, so they say nothing of what a pull request lacks.
	let changes = ready.filter(|_| pull.opened.is_none());
	let facts = div()
		.flex()
		.flex_auto()
		.min_w_0()
		.flex_wrap()
		.items_center()
		.gap(px(2.))
		.overflow_hidden()
		.children(pull.opened.as_ref().map(|opened| number(opened, cx)))
		.children(changes.map(|ready| {
			leads(fact("ready-files", cx), chat, || {
				ChatEvent::ReadChanges(None)
			})
			.child(icon(IconName::Diff).color(cx.theme().text_3))
			.child(task::files(ready.files, cx))
			.child(counts(ready.added, ready.removed, cx))
		}))
		.children(changes.filter(|ready| ready.unchecked > 0).map(|ready| {
			leads(fact("ready-unchecked", cx), chat, || ChatEvent::ReadAudit)
				.child(icon(IconName::Warning).color(cx.theme().warn_ink))
				.child(task::unchecked(ready.unchecked, cx))
		}))
		.children(
			pull.opened
				.as_ref()
				.map(|opened| standing(opened, &waits, state.read(cx), cx))
				.unwrap_or_default(),
		);

	// Where there is no room, what can be done goes under what is known.
	let bar = bar.flex_wrap().child(facts);
	let end = div()
		.flex()
		.flex_none()
		.ml_auto()
		.items_center()
		.gap(px(6.));
	if let Some(step) = pull.step {
		let doing = match step {
			PullStep::Preparing => text::preparing(cx),
			PullStep::Copying => text::copying(cx),
			PullStep::Committing => text::committing(cx),
			PullStep::Pushing => text::pushing(cx),
			PullStep::Opening => text::opening(cx),
			PullStep::Fetching => text::fetching(cx),
		};
		let doing = div().px(px(8.)).text_color(cx.theme().text_3).child(doing);
		return Some(bar.child(end.child(doing).children(outside)));
	}

	let mend = read
		.filter(|_| is_open && !at_work && waits.for_agent())
		.map(|read| {
			let told = text::to_mend(read, of_others, cx);
			let state = state.clone();
			// Only one button of the line stands out.
			let kind = if send {
				ButtonKind::Flat
			} else {
				ButtonKind::Main
			};
			action("mend-pull-request", text::mend(cx), kind).on_click(move |_, _, cx| {
				let command = PullCommand::Mend {
					task,
					text: told.clone(),
				};
				state.read(cx).send(Command::Pull(command));
			})
		});
	let send = send.then(|| {
		// A merged or closed one takes no more commits.
		let label = if pull.opened.is_some() && is_open {
			text::send_changes(cx)
		} else {
			task::open_pull_request(cx)
		};
		let state = state.clone();
		let button = action("open-pull-request", label, ButtonKind::Main).focus(focus);
		button.on_click(move |_, _, cx| {
			state.read(cx).send(Command::Pull(PullCommand::Send(task)));
		})
	});
	Some(bar.child(end.children(mend).children(send).children(outside)))
}

fn action(id: &'static str, label: &'static str, kind: ButtonKind) -> Button {
	button(id, label).kind(kind).height(28.)
}

pub fn fact(id: &'static str, cx: &App) -> Stateful<Div> {
	let hover = cx.theme().fill_1;
	div()
		.id(id)
		.flex()
		.flex_none()
		.items_center()
		.gap(px(7.))
		.h(px(28.))
		.px(px(8.))
		.rounded(px(7.))
		.whitespace_nowrap()
		.hover(move |style| style.bg(hover))
}

/// What is known goes to where it is read.
pub fn leads(fact: Stateful<Div>, chat: &Entity<Chat>, to: fn() -> ChatEvent) -> Stateful<Div> {
	let chat = chat.clone();
	fact.role(Role::Button)
		.tab_index(0)
		.on_click(move |_, _, cx| chat.update(cx, |_, cx| cx.emit(to())))
}

fn visit(url: &str) -> impl Fn(&mut App) + use<> {
	let url = url.to_owned();
	move |cx| {
		// What GitHub says is only opened when it is a page.
		if url.starts_with("https://") {
			cx.open_url(&url);
		}
	}
}

fn outside(url: &str, cx: &App) -> impl IntoElement + use<> {
	let visit = visit(url);
	div().flex_none().child(
		icon_button(
			"pull-request-outside",
			IconName::Open,
			text::open_outside(cx),
		)
		.hint(HintSide::Above, HintAlign::Right)
		.on_click(move |_, _, cx| visit(cx)),
	)
}

fn number(opened: &Opened, cx: &App) -> impl IntoElement + use<> {
	let theme = cx.theme();
	let color = match opened.state {
		forge::State::Open => theme.ok,
		forge::State::Draft => theme.text_3,
		forge::State::Merged { .. } => theme.accent_ink,
		forge::State::Closed => theme.bad_ink,
	};
	let visit = visit(&opened.url);
	fact("pull-request-number", cx)
		.role(Role::Link)
		.tab_index(0)
		.weight(600.)
		.child(icon(IconName::PullRequest).color(color))
		.child(text::number(opened.number, cx))
		.on_click(move |_, _, cx| visit(cx))
}

/// How the pull request is doing, a few words for each thing.
fn standing(opened: &Opened, waits: &Waits, state: &AppState, cx: &App) -> Vec<Stateful<Div>> {
	let theme = cx.theme();
	let said = |id: &'static str, mark: Option<(IconName, Hsla)>, what: SharedString| {
		fact(id, cx)
			.children(mark.map(|(name, color)| icon(name).color(color)))
			.child(what)
	};
	match opened.state {
		forge::State::Merged { at } => {
			let closes = forge::closes_at(at, state.settings.close_after_days);
			let day = project::closes_on(closes, state.now, cx);
			return vec![said(
				"pull-merged",
				None,
				text::merged_closes(&day, cx).into(),
			)];
		}
		forge::State::Closed => {
			let mark = Some((IconName::Close, theme.bad_ink));
			return vec![said("pull-closed", mark, text::closed(cx).into())];
		}
		forge::State::Open | forge::State::Draft => {}
	}
	let Some(read) = opened.read.as_deref() else {
		return Vec::new();
	};
	let mut facts = Vec::new();
	if opened.state == forge::State::Draft {
		facts.push(said("pull-draft", None, text::draft(cx).into()));
	}
	let troubles = usize::from(waits.failing > 0) + usize::from(waits.conflicts);
	if let Some((mark, what)) = checks(read, waits, cx) {
		facts.push(said("pull-checks", Some(mark), what));
	}
	if waits.conflicts {
		let mark = Some((IconName::Warning, theme.warn_ink));
		facts.push(said("pull-conflicts", mark, text::conflicts(cx).into()));
	}
	if waits.comments > 0 {
		let mark = Some((IconName::Comment, theme.warn_ink));
		// With more in the line, the mark and how many are enough.
		let what = if troubles > 0 {
			waits.comments.to_string()
		} else {
			text::comments(waits.comments, cx)
		};
		facts.push(said("pull-comments", mark, what.into()));
	}
	if waits.changes_requested {
		let mark = Some((IconName::Warning, theme.warn_ink));
		let what = text::changes_requested(cx).into();
		facts.push(said("pull-review", mark, what));
	} else if waits.mergeable {
		let mark = Some((IconName::Check, theme.ok));
		facts.push(said("pull-review", mark, text::mergeable(cx).into()));
	} else if read.decision == Some(Decision::Approved) {
		let mark = Some((IconName::Check, theme.ok));
		facts.push(said("pull-review", mark, text::approved(cx).into()));
	} else if read.decision == Some(Decision::ReviewRequired) && troubles == 0 {
		facts.push(said("pull-review", None, text::review_pending(cx).into()));
	}
	facts
}

fn checks(read: &PullRequest, waits: &Waits, cx: &App) -> Option<((IconName, Hsla), SharedString)> {
	let theme = cx.theme();
	let is = |states: &[CheckState]| {
		read.checks
			.iter()
			.any(|check| states.contains(&check.state))
	};
	if waits.failing > 0 {
		let what = text::checks_fail(waits.failing, cx);
		Some(((IconName::Close, theme.bad_ink), what.into()))
	} else if is(&[CheckState::Pending, CheckState::Running]) {
		Some(((IconName::Clock, theme.text_3), text::checking(cx).into()))
	} else if is(&[CheckState::Passed]) {
		Some(((IconName::Check, theme.ok), text::checks_pass(cx).into()))
	} else {
		None
	}
}

pub fn troubled(
	said: Said,
	reading: bool,
	task: TaskId,
	state: &Entity<AppState>,
	cx: &App,
) -> Div {
	let theme = cx.theme();
	let Said { what, detail, fix } = said;
	let fix = fix.map(|(label, fix)| {
		let state = state.clone();
		action("pull-request-fix", label, ButtonKind::Main).on_click(move |_, _, cx| {
			let command = match &fix {
				Fix::Visit(url) => return cx.open_url(url),
				Fix::Again if reading => PullCommand::Refresh(task),
				Fix::Again => PullCommand::Send(task),
				Fix::Tell(text) => PullCommand::Mend {
					task,
					text: text.clone(),
				},
			};
			state.read(cx).send(Command::Pull(command));
		})
	});
	div()
		.flex()
		.flex_1()
		.min_w_0()
		.items_center()
		.gap(px(8.))
		.pl(px(8.))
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
		.children(fix)
}
