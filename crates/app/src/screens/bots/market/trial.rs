//! An agent of the market beside the one it does the job of: what each one found in a task of the
//! person, and how to see it in another one.

use astreo_engine::{AgentRequest, Command, Listing, TaskId, ToTry, Trial, Untried};
use astreo_ui::{
	ActiveTheme, Button, ButtonKind, HintAlign, HintSide, IconName, Menu, TextExt, button, card,
	icon, menu, menu_item,
};
use gpui::{AnyElement, App, Context, Div, Window, div, prelude::*, px};

use super::{
	HEADER, MarketScreen,
	detail::{heading, shot, took},
};
use crate::{look, screens::bots::acts, text::agents as words};

impl MarketScreen {
	/// Asks whether to try the one that is open in the last task where it can be, when there is nothing
	/// of it to see yet.
	pub(super) fn ask_to_try(&mut self, cx: &mut Context<Self>) {
		let agents = &self.state.read(cx).agents;
		let mut market = agents.market.iter();
		let listing = market.find(|it| Some(&it.key) == self.open.as_ref());
		let Some(listing) = listing.filter(|it| it.trial.is_none()) else {
			return;
		};
		let mut tasks = agents.to_try.iter();
		let task = tasks.find(|it| it.listing == listing.key && !it.is_tried);
		self.trying = task.map(|it| it.task);
		cx.notify();
	}

	/// What there is to see of it, and what is being asked or done about it.
	pub(super) fn trial(&self, listing: &Listing, cx: &mut Context<Self>) -> Option<Div> {
		let asked = self.question(listing, cx);
		let trial = listing.trial.as_ref();
		let table = trial.map(|trial| self.compared(listing, trial, cx));
		(asked.is_some() || table.is_some()).then(|| {
			div()
				.children(asked.map(|asked| div().mt(px(28.)).child(asked)))
				.children(table)
		})
	}

	/// The way to the first trial, for who is over the top of the page.
	pub(super) fn try_on(
		&self,
		listing: &Listing,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		if listing.trial.is_some() || self.question(listing, cx).is_some() {
			return None;
		}
		let (inside, shows) = acts("try-on-keys", window, cx);
		let face = || {
			button("try-on", words::try_on_yours(cx))
				.kind(ButtonKind::Bare)
				.height(28.)
		};
		let hidden = div()
			.when(!shows, |face| {
				face.opacity(0.)
					.group_hover(HEADER, |style| style.opacity(1.))
			})
			.child(face());
		let tasks = self.tasks(listing, hidden, Some(face()), cx)?;
		// Nothing makes room for what is not seen.
		let place = div().absolute().top_full().right_0().mt(px(4.));
		Some(place.track_focus(&inside).child(tasks))
	}

	/// The tasks where it can be seen. To look at one where it has not been spends, so that is asked.
	fn tasks(
		&self,
		listing: &Listing,
		face: impl IntoElement,
		open: Option<Button>,
		cx: &mut Context<Self>,
	) -> Option<Menu> {
		let shown = listing.trial.as_ref().map(|trial| &trial.task);
		let agents = self.state.read(cx).agents.clone();
		let tasks = agents.to_try.iter().filter(|it| it.listing == listing.key);
		let items: Vec<_> = tasks
			.map(|it| {
				let (screen, ToTry { task, is_tried, .. }) = (cx.entity(), it.clone());
				let item = menu_item(it.title.clone(), move |_, cx| {
					screen.update(cx, |screen, cx| {
						if is_tried {
							screen.try_it(task, cx);
						} else {
							screen.trying = Some(task);
							cx.notify();
						}
					});
				});
				let item = item.chosen(is_tried && Some(&it.title) == shown);
				if is_tried {
					item.note(words::tried_already(cx))
				} else {
					item
				}
			})
			.collect();
		if items.is_empty() {
			return None;
		}
		let tasks = menu("tasks-to-try", words::try_on_yours(cx), face).items(items);
		let tasks = tasks.place(HintSide::Below, HintAlign::Right);
		Some(match open {
			Some(open) => tasks.trigger_when_open(open),
			None => tasks,
		})
	}

	fn try_it(&mut self, task: TaskId, cx: &mut Context<Self>) {
		self.trying = None;
		if let Some(listing) = self.open.clone() {
			let request = AgentRequest::Try { listing, task };
			self.state.read(cx).send(Command::Agents(request));
		}
		cx.notify();
	}

	/// Whether to do it, that it is being done, or why it could not be.
	fn question(&self, listing: &Listing, cx: &mut Context<Self>) -> Option<Div> {
		let state = self.state.read(cx);
		let agents = state.agents.clone();
		let account = look::agent_name(state.settings.roles.reviews.agent);
		let name = words::name(&listing.title, cx);
		let leave = |label: &'static str| {
			let state = self.state.clone();
			button("leave-trial", label)
				.height(32.)
				.on_click(move |_, _, cx| {
					let leave = AgentRequest::LeaveTrial;
					state.read(cx).send(Command::Agents(leave));
				})
		};
		let mut tasks = agents.to_try.iter();
		let asked = tasks.find(|it| it.listing == listing.key && Some(it.task) == self.trying);
		if let Some(asked) = asked {
			let task = asked.task;
			let not_now = button("not-now", words::not_now(cx))
				.height(32.)
				.on_click(cx.listener(|screen, _, _, cx| {
					screen.trying = None;
					cx.notify();
				}));
			let yes = button("try-now", words::try_now(cx))
				.kind(ButtonKind::Main)
				.height(32.)
				.on_click(cx.listener(move |screen, _, _, cx| screen.try_it(task, cx)));
			return Some(said(
				words::try_on(&name, &asked.title, cx),
				Some(words::trial_spends(account, cx)),
				[not_now.into_any_element(), yes.into_any_element()],
				cx,
			));
		}
		let trying = agents.trying.as_ref();
		let trying = trying.filter(|trying| trying.listing == listing.key)?;
		let Some(why) = trying.failed else {
			return Some(said(
				words::is_looking(&name, &trying.title, cx),
				None,
				[leave(words::stop_it(cx)).into_any_element()],
				cx,
			));
		};
		let why = match why {
			Untried::NotLooked(why) => words::not_looked_because(why, cx),
			Untried::Changed => words::task_changed(cx),
		};
		Some(said(
			words::not_compared(&name, &trying.title, cx),
			Some(why.to_owned()),
			[leave(words::close(cx)).into_any_element()],
			cx,
		))
	}

	fn compared(&self, listing: &Listing, trial: &Trial, cx: &mut Context<Self>) -> Div {
		let other_task = button("other-task", words::other_task(cx))
			.kind(ButtonKind::Bare)
			.height(28.)
			.icon(IconName::Reload);
		let other_task = self.tasks(listing, other_task, None, cx);
		let theme = cx.theme();
		let cell = || {
			div()
				.w(px(104.))
				.flex_none()
				.flex()
				.items_center()
				.justify_center()
				.gap(px(8.))
		};
		let seen = |seen: bool| {
			cell().child(if seen {
				icon(IconName::Check)
					.size(17.)
					.stroke(1.6)
					.color(theme.ok)
					.into_any_element()
			} else {
				div()
					.w(px(10.))
					.h(px(1.5))
					.bg(theme.text_3)
					.into_any_element()
			})
		};
		let who = |n: usize, name: &str, face| {
			cell()
				.weight(500.)
				.child(look::face(("trial", n), face, 22.))
				.child(div().min_w_0().truncate().child(name.to_owned()))
		};
		let rows = trial.rows.iter().enumerate().map(|(n, row)| {
			let tint = gpui::Hsla::from(gpui::rgb(listing.face.color)).opacity(0.1);
			let first = n == 0 && !row.shots.is_empty();
			div()
				.border_t_1()
				.border_color(theme.line_1)
				.when(first, |block| block.bg(tint))
				.child(
					div()
						.flex()
						.items_center()
						.min_h(px(46.))
						.pl(px(18.))
						.pr(px(8.))
						.type_size(14., 20.)
						.when(first, |line| line.weight(500.))
						.child(div().flex_1().min_w_0().child(row.text.clone()))
						.child(seen(row.rival))
						.child(seen(row.found)),
				)
				.when(!row.shots.is_empty(), |block| {
					block.child(
						div()
							.flex()
							.flex_wrap()
							.gap(px(40.))
							.pt(px(4.))
							.px(px(18.))
							.pb(px(18.))
							.children(
								row.shots
									.iter()
									.map(|(title, note, whole)| shot(title, note, *whole, cx)),
							),
					)
				})
		});
		let none = trial.rows.is_empty().then(|| {
			div()
				.border_t_1()
				.border_color(theme.line_1)
				.flex()
				.items_center()
				.h(px(46.))
				.px(px(18.))
				.type_size(14., 20.)
				.child(words::none_found(cx))
		});
		div()
			.child(heading(words::tried_on(&trial.task, cx)).children(other_task))
			.child(
				card(cx)
					.rounded(px(14.))
					.overflow_hidden()
					.child(
						div()
							.flex()
							.items_center()
							.h(px(46.))
							.pl(px(18.))
							.pr(px(8.))
							.child(
								div()
									.flex_1()
									.text_color(theme.text_3)
									.child(words::failures_found(cx)),
							)
							.child(who(0, &words::name(&trial.rival.0, cx), trial.rival.1))
							.child(who(1, &words::name(&listing.title, cx), listing.face)),
					)
					.children(rows)
					.children(none)
					.child(
						div()
							.flex()
							.items_center()
							.h(px(43.))
							.border_t_1()
							.border_color(theme.line_1)
							.pl(px(18.))
							.pr(px(8.))
							.text_color(theme.text_3)
							.tabular()
							.child(div().flex_1().child(words::time_taken(cx)))
							.child(cell().child(took(trial.rival_seconds.into(), cx)))
							.child(cell().child(took(trial.seconds.into(), cx))),
					),
			)
	}
}

/// A few words in a box, with what can be done about them.
fn said(
	title: String,
	more: Option<String>,
	acts: impl IntoIterator<Item = AnyElement>,
	cx: &App,
) -> Div {
	let more = more.map(|more| div().mt(px(2.)).text_color(cx.theme().text_2).child(more));
	card(cx)
		.rounded(px(14.))
		.flex()
		.flex_wrap()
		.items_center()
		.gap(px(14.))
		.px(px(18.))
		.py(px(14.))
		.child(
			div()
				.flex_1()
				.min_w(px(220.))
				.child(div().type_size(14., 20.).weight(500.).child(title))
				.children(more),
		)
		.child(div().flex().gap(px(8.)).children(acts))
}
