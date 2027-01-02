//! One task: as a card of a column and as a line of the list.

use std::sync::Arc;

use astreo_engine::{Bot, BotTask, Card, Command, Need, Task, TaskState, bots::Tells};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, agent_mark, button, counts, tile};
use gpui::{
	AnyElement, App, BoxShadow, Context, Div, Role, SharedString, Stateful, div, prelude::*, px,
};

use super::{
	BoardScreen,
	items::{self, Item, Key},
};
use crate::{
	look, sidebar,
	text::{board as words, reaching, review},
};

/// What the card of a bot says of one of its jobs.
fn bot_note(task: &BotTask, bot: Option<&Arc<Bot>>, cx: &App) -> String {
	let Some(job) = &task.job else {
		return task.note.clone();
	};
	let mut note = bot.map(|bot| format!("{}. ", bot.name)).unwrap_or_default();
	note.push_str(&crate::text::bots::schedule(job.when, cx));
	note.push_str(". ");
	note.push_str(match job.good {
		Some(true) => words::last_went_well(cx),
		Some(false) => words::last_went_badly(cx),
		None => words::not_done_yet(cx),
	});
	if job.tells == Tells::Failing {
		note.push(' ');
		note.push_str(words::only_if_bad(cx));
	}
	note
}

/// What is said of a task, in the fewest words that tell what is going on.
fn note(task: &Task, card: &Card, waits: bool, cx: &App) -> Option<String> {
	if waits {
		return Some(words::waits_for_place(cx).to_owned());
	}
	let told = match &task.state {
		TaskState::Waiting(Need::Review { .. }) => card.unchecked.map(|count| {
			if count == 0 {
				words::finished(cx).to_owned()
			} else {
				words::finished_unchecked(count, cx)
			}
		}),
		TaskState::Waiting(Need::Plan) | TaskState::Paused => {
			card.plan.as_ref().map(|reasons| match reasons.first() {
				Some(reason) => words::approve_first(&review::reason(*reason, cx), cx),
				None => words::approve_plan(cx).to_owned(),
			})
		}
		TaskState::Waiting(Need::Answer) => {
			let question = card.question.as_ref();
			question.map(|it| reaching::asks_in_line(&it.text, it.reaching.as_ref(), cx))
		}
		TaskState::Working { .. } => card.note.clone(),
		TaskState::Done => card.merged.then(|| words::merged(cx).to_owned()),
		TaskState::Sent => Some(words::pull_request_sent(cx).to_owned()),
	};
	told.or_else(|| sidebar::task_note(&task.state, cx))
		.filter(|note| !note.is_empty())
}

/// A line of one pixel and a half around the card in hand, or of one inside the edge of the rest.
fn edge(on: bool, cx: &App) -> Vec<BoxShadow> {
	let theme = cx.theme();
	let shadow = |color, spread| BoxShadow::new(px(0.), px(0.), color).spread_radius(px(spread));
	vec![if on {
		shadow(theme.accent, 1.5)
	} else {
		shadow(theme.line_1, 1.).inset()
	}]
}

/// The first row: whose it is, what it is called and when.
fn title(mark: impl IntoElement, title: String, when: String, waiting: bool, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(20.))
		.child(mark)
		.child(div().min_w_0().truncate().weight(600.).child(title))
		.child(
			div()
				.ml_auto()
				.flex_none()
				.tabular()
				.small()
				.text_color(if waiting {
					theme.warn_ink
				} else {
					theme.text_3
				})
				.child(when),
		)
}

fn said(note: String) -> Div {
	div()
		.mt(px(6.))
		.line_height(px(19.))
		.text_pretty()
		.child(note)
}

impl BoardScreen {
	/// The tile of a project and, after it, its name and the branch.
	fn whereabouts(&self, task: Option<&Task>, project: astreo_engine::ProjectId, cx: &App) -> Div {
		let theme = cx.theme();
		let Some(project) = self.state.read(cx).world.project(project) else {
			return div();
		};
		let words = match task.and_then(|task| task.branch.as_ref()) {
			Some(branch) => format!("{} · {branch}", project.name),
			None => project.name.clone(),
		};
		div()
			.flex()
			.items_center()
			.gap(px(6.))
			.min_w_0()
			.type_size(12., 18.)
			.text_color(theme.text_3)
			.child(tile(look::tile(project.look), 15.))
			.child(div().min_w_0().truncate().child(words))
	}

	fn surface(&self, key: Key, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let id = match key {
			Key::Task(task) => ("card", task.0 as u64),
			Key::Bot(at) => ("bot-task", at as u64),
		};
		div()
			.id(id)
			.role(Role::Button)
			.pt(px(10.))
			.px(px(12.))
			.pb(px(11.))
			.rounded(px(10.))
			.bg(theme.card)
			.shadow(edge(on, cx))
			.on_click(cx.listener(move |this, event, _, cx| this.clicked(key, event, cx)))
	}

	pub(super) fn card(&self, item: &Item, on: bool, cx: &mut Context<Self>) -> AnyElement {
		let now = self.state.read(cx).now;
		match item {
			Item::Head(_) => div().into_any_element(),
			Item::Bot { at, task } => {
				let bot = self.state.read(cx).world.bot(task.bot);
				let mark = bot.map(|bot| look::bot(bot, 18., true));
				let when = items::when_next(task.at, now, cx);
				let about = task
					.project
					.map(|project| self.whereabouts(None, project, cx).mt(px(4.)));
				let text = cx.theme().text_2;
				self.surface(Key::Bot(*at), on, cx)
					.child(title(
						div().flex_none().children(mark),
						task.title.clone(),
						when,
						false,
						cx,
					))
					.children(about)
					.child(
						said(bot_note(task, self.state.read(cx).world.bot(task.bot), cx))
							.text_color(text),
					)
					.into_any_element()
			}
			Item::Task {
				task,
				card,
				closed,
				waits,
			} => {
				let theme = cx.theme();
				let working = matches!(task.state, TaskState::Working { .. });
				let waiting = matches!(task.state, TaskState::Waiting(_));
				let done = matches!(task.state, TaskState::Done);
				let mark = agent_mark(look::mark(task.agent), 15., done, cx).into_any_element();
				let when = match closed {
					Some(at) => items::when_closed(*at, now, cx),
					None => crate::text::time::ago(task.changed_at, now, cx),
				};
				let note = match closed {
					Some(_) => card.merged.then(|| words::merged(cx).to_owned()),
					None => note(task, card, *waits, cx),
				};
				let about = self.whereabouts(Some(task), task.project, cx).mt(px(4.));
				let progress = card
					.progress
					.filter(|(_, total)| working && *total > 0 && !waits);
				let dashes = progress.map(|(finished, total)| {
					div()
						.flex()
						.gap(px(2.))
						.h(px(4.))
						.mt(px(10.))
						.children((0..total).map(|step| {
							div()
								.flex_1()
								.rounded(px(1.))
								.bg(match step.cmp(&finished) {
									std::cmp::Ordering::Less => theme.text_3,
									std::cmp::Ordering::Equal => theme.text_1.opacity(0.88),
									std::cmp::Ordering::Greater => theme.fill_3,
								})
						}))
				});
				let end = match progress {
					// Before the first step is done, it is on the first.
					Some((finished, total)) => {
						Some(div().child(words::done_of(finished.max(1).min(total), total, cx)))
					}
					None => card.tests.filter(|_| !done && !working).map(|tests| {
						div()
							.text_color(theme.ok_ink)
							.child(words::tests(tests, cx))
					}),
				};
				let facts = (card.changed.is_some() || end.is_some()).then(|| {
					div()
						.flex()
						.items_center()
						.flex_wrap()
						.gap_x(px(8.))
						.mt(px(8.))
						.tabular()
						.small()
						.text_color(theme.text_3)
						.children(
							card.changed
								.map(|changed| counts(changed.added, changed.removed, cx)),
						)
						.children(
							card.changed
								.and_then(|changed| changed.files)
								.filter(|_| !working)
								.map(|files| div().child(words::files(files, cx))),
						)
						.children(end.map(|end| end.ml_auto()))
				});
				let text = theme.text_2;
				let actions = closed
					.is_none()
					.then(|| self.actions(task, card, on, cx))
					.flatten();
				self.surface(Key::Task(task.id), on, cx)
					.child(title(mark, task.title.clone(), when, waiting, cx))
					.child(about)
					.children(note.map(|note| said(note).text_color(text)))
					.children(dashes)
					.children(facts)
					.children(actions)
					.into_any_element()
			}
		}
	}

	/// What the person can do from the card itself, when the task waits for them.
	fn actions(&self, task: &Task, card: &Card, on: bool, cx: &mut Context<Self>) -> Option<Div> {
		let TaskState::Waiting(need) = task.state else {
			return None;
		};
		let id = task.id;
		let open = |name: &'static str, label: &'static str, cx: &mut Context<Self>| {
			let this = cx.weak_entity();
			button((name, id.0 as u64), label).on_click(move |_, _, cx| {
				cx.stop_propagation();
				this.update(cx, |this, cx| this.open(id, false, cx)).ok();
			})
		};
		let mut buttons = Vec::new();
		match need {
			Need::Review { .. } => {
				if card.can_open {
					let this = cx.weak_entity();
					let main = button(("open-pr", id.0 as u64), words::open_pull_request(cx))
						.kind(ButtonKind::Main)
						.on_click(move |_, _, cx| {
							cx.stop_propagation();
							this.update(cx, |this, cx| this.open_to_send(id, cx)).ok();
						});
					buttons.push(if on { main.key("⏎") } else { main });
				}
				if card.changed.is_some() {
					buttons.push(open("read-changes", words::read_changes(cx), cx));
				}
			}
			Need::Plan if card.plan.is_some() => {
				buttons.push(open("see-plan", words::see_plan(cx), cx));
			}
			Need::Plan | Need::Answer => {}
		}
		if need == Need::Answer
			&& let Some(question) = &card.question
			// More than fit in a card are answered in the task.
			&& question.options.len() <= 3
		{
			let reaching = question.reaching.as_ref();
			for (at, option) in question.options.iter().enumerate() {
				let (state, answer, question) = (self.state.clone(), option.clone(), question.id);
				let name: SharedString = format!("answer-{}", id.0).into();
				let option = reaching::option(option, reaching, cx);
				buttons.push(button((name, at), option).on_click(move |_, _, cx| {
					cx.stop_propagation();
					state.read(cx).send(Command::Answer {
						task: id,
						question,
						text: answer.clone(),
					});
				}));
			}
		}
		(!buttons.is_empty()).then(|| {
			div()
				.flex()
				.flex_wrap()
				.gap(px(6.))
				.mt(px(10.))
				.children(buttons)
		})
	}

	/// A task in the list, all in one line.
	pub(super) fn line(&self, item: &Item, on: bool, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let (key, mark, name, about, note, when, waiting) = match item {
			Item::Head(_) => return div().into_any_element(),
			Item::Bot { at, task } => {
				let bot = self.state.read(cx).world.bot(task.bot);
				(
					Key::Bot(*at),
					div()
						.flex_none()
						.children(bot.map(|bot| look::bot(bot, 18., true)))
						.into_any_element(),
					task.title.clone(),
					task.project
						.map(|project| self.whereabouts(None, project, cx)),
					Some(bot_note(task, bot, cx)),
					items::when_next(task.at, now, cx),
					false,
				)
			}
			Item::Task {
				task,
				card,
				closed,
				waits,
			} => (
				Key::Task(task.id),
				agent_mark(
					look::mark(task.agent),
					15.,
					matches!(task.state, TaskState::Done),
					cx,
				)
				.into_any_element(),
				task.title.clone(),
				Some(self.whereabouts(Some(task), task.project, cx)),
				match closed {
					Some(_) => card.merged.then(|| words::merged(cx).to_owned()),
					None => note(task, card, *waits, cx),
				},
				match closed {
					Some(at) => items::when_closed(*at, now, cx),
					None => crate::text::time::ago(task.changed_at, now, cx),
				},
				matches!(task.state, TaskState::Waiting(_)),
			),
		};
		let id = match key {
			Key::Task(task) => ("line", task.0 as u64),
			Key::Bot(at) => ("bot-line", at as u64),
		};
		div()
			.id(id)
			.role(Role::Button)
			.w_full()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(34.))
			.px(px(10.))
			.rounded(px(7.))
			.when(on, |line| line.bg(theme.fill_2))
			.when(!on, |line| line.hover(|style| style.bg(theme.fill_1)))
			.child(mark)
			.child(
				div()
					.flex_none()
					.w(px(260.))
					.truncate()
					.weight(600.)
					.child(name),
			)
			.child(div().flex_none().w(px(220.)).children(about))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.text_color(theme.text_2)
					.children(note),
			)
			.child(
				div()
					.flex_none()
					.tabular()
					.small()
					.text_color(if waiting {
						theme.warn_ink
					} else {
						theme.text_3
					})
					.child(when),
			)
			.on_click(cx.listener(move |this, event, _, cx| this.clicked(key, event, cx)))
			.into_any_element()
	}
}
