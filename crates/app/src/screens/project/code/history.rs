//! What was done in a project, the last first. It is only looked at.

use std::sync::Arc;

use astreo_engine::{
	Command,
	browse::{Author, CodeCommand, CodeOf, CommitList, Signed},
	project::Error,
};
use astreo_ui::{ActiveTheme, IconName, TextExt, agent_mark, icon};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, ListAlignment,
	ListState, Render, Role, SharedString, Subscription, Window, div, list, prelude::*, px,
};

use super::quiet;
use crate::{
	AppState, Changed,
	actions::{FirstRow, LastRow, NextRow, PreviousRow, ROWS},
	look,
	text::code::{self as text, Age},
};

/// How many rows before the end the next ones are asked for.
const AHEAD: usize = 30;

pub enum HistoryEvent {
	/// The person looks at this commit.
	Chosen(Arc<Signed>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
	Group(Age),
	Commit(usize),
}

pub struct HistoryList {
	of: CodeOf,
	state: Entity<AppState>,
	history: Option<Result<Arc<CommitList>, Error>>,
	items: Vec<Item>,
	current: Option<String>,
	list: ListState,
	/// With how many commits more were asked for, not to ask twice.
	asked_with: usize,
	focus: FocusHandle,
	_subscription: Subscription,
}

impl EventEmitter<HistoryEvent> for HistoryList {}

impl Focusable for HistoryList {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl HistoryList {
	pub fn new(of: CodeOf, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, move |this, _, event, cx| match event {
			Changed::Code(changed) if *changed == of => this.load(cx),
			// What was done today is from yesterday at midnight.
			Changed::Time => this.group(cx),
			_ => {}
		});
		let mut this = Self {
			of,
			state,
			history: None,
			items: Vec::new(),
			current: None,
			list: ListState::new(0, ListAlignment::Top, px(300.)),
			asked_with: 0,
			focus: cx.focus_handle().tab_stop(true),
			_subscription: subscription,
		};
		this.load(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let known = self.state.read(cx).code(self.of);
		let history = known.and_then(|code| code.history.clone());
		if let (Some(Ok(new)), Some(Ok(old))) = (&history, &self.history)
			&& Arc::ptr_eq(new, old)
		{
			return;
		}
		let was = self.known().map(|history| history.branch.clone());
		self.history = history;
		self.asked_with = 0;
		let now = self.known().map(|history| history.branch.clone());
		if was.is_some() && was != now {
			self.current = None;
			self.items.clear();
			self.list.reset(0);
		}
		self.group(cx);
		if self.current.is_none() && !self.items.is_empty() {
			self.choose(0, cx);
		}
	}

	fn known(&self) -> Option<&Arc<CommitList>> {
		self.history.as_ref()?.as_ref().ok()
	}

	/// Puts each commit under the name of its time.
	fn group(&mut self, cx: &mut Context<Self>) {
		let now = self.state.read(cx).now;
		let mut items = Vec::new();
		let mut last = None;
		let commits = self.known().map_or(&[][..], |history| &history.commits);
		for (at, signed) in commits.iter().enumerate() {
			// One made in another computer can be out of its order.
			let age = Age::of(signed.commit.when, now).max(last.unwrap_or(Age::Today));
			if last != Some(age) {
				items.push(Item::Group(age));
				last = Some(age);
			}
			items.push(Item::Commit(at));
		}
		// What is the same stays where it is, so the list does not jump when more arrives.
		let same = items
			.iter()
			.zip(&self.items)
			.take_while(|(new, old)| new == old);
		let same = same.count();
		if same < self.items.len() || same < items.len() {
			self.list.splice(same..self.items.len(), items.len() - same);
		}
		self.items = items;
		cx.notify();
	}

	/// Marks a commit that was opened from somewhere else.
	pub fn show(&mut self, commit: &str, cx: &mut Context<Self>) {
		self.current = Some(commit.to_owned());
		if let Some(at) = self.at() {
			self.list.scroll_to_reveal_item(at);
		}
		cx.notify();
	}

	/// The place in the list of the commit in sight.
	fn at(&self) -> Option<usize> {
		let current = self.current.as_ref()?;
		let commits = &self.known()?.commits;
		let commit = commits
			.iter()
			.position(|signed| signed.commit.id == *current)?;
		self.items
			.iter()
			.position(|item| *item == Item::Commit(commit))
	}

	fn choose(&mut self, commit: usize, cx: &mut Context<Self>) {
		let signed = self.known().and_then(|history| history.commits.get(commit));
		let Some(signed) = signed.cloned() else {
			return;
		};
		self.current = Some(signed.commit.id.clone());
		if let Some(at) = self.at() {
			// The name of its group goes with the first one.
			self.list
				.scroll_to_reveal_item(if at == 1 { 0 } else { at });
		}
		cx.emit(HistoryEvent::Chosen(signed));
		cx.notify();
	}

	fn step(&mut self, forwards: bool, cx: &mut Context<Self>) {
		let commit = match self.at().map(|at| self.items[at]) {
			Some(Item::Commit(at)) if forwards => at + 1,
			Some(Item::Commit(at)) => at.saturating_sub(1),
			_ => 0,
		};
		self.choose(commit, cx);
	}

	fn item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let Some(history) = self.known().cloned() else {
			return div().into_any_element();
		};
		let count = history.commits.len();
		if index + AHEAD >= self.items.len() && history.more && self.asked_with != count {
			self.asked_with = count;
			let more = Command::Code(self.of, CodeCommand::MoreHistory);
			self.state.read(cx).send(more);
		}
		let theme = cx.theme();
		let commit = match self.items.get(index) {
			Some(Item::Commit(commit)) => *commit,
			Some(Item::Group(age)) => {
				return div()
					.id(("group", index))
					.role(Role::Heading)
					.pt(px(if index == 0 { 10. } else { 14. }))
					.px(px(10.))
					.pb(px(5.))
					.type_size(12., 16.)
					.weight(500.)
					.text_color(theme.text_3)
					.child(age.name(cx))
					.into_any_element();
			}
			None => return div().into_any_element(),
		};
		let signed = &history.commits[commit];
		let is_current = self.current.as_ref() == Some(&signed.commit.id);
		let now = self.state.read(cx).now;
		let title = SharedString::from(signed.commit.summary.clone());
		let line = div()
			.flex()
			.gap(px(8.))
			.type_size(13., 18.)
			.child(div().flex_1().min_w_0().truncate().child(title.clone()))
			.child(
				div()
					.flex_none()
					.text_size(px(12.))
					.text_color(theme.text_3)
					.child(text::when(signed.commit.when, now, cx)),
			);
		let by = div()
			.type_size(12., 16.)
			.text_color(theme.text_3)
			.truncate()
			.child(author(&signed.by, cx));
		div()
			.id(("commit", commit))
			.role(Role::ListItem)
			.aria_label(title)
			.aria_selected(is_current)
			.w_full()
			.flex()
			.gap(px(10.))
			.pt(px(7.))
			.px(px(10.))
			.pb(px(8.))
			.rounded(px(8.))
			.map(|row| {
				if is_current {
					row.bg(theme.fill_3)
				} else {
					row.hover(|style| style.bg(theme.fill_1))
				}
			})
			.child(
				div()
					.flex_none()
					.pt(px(2.))
					.child(author_mark(&signed.by, 15., cx)),
			)
			.child(div().flex_1().min_w_0().child(line).child(by))
			.on_click(cx.listener(move |this, _, window, cx| {
				window.focus(&this.focus, cx);
				this.choose(commit, cx);
			}))
			.into_any_element()
	}
}

/// Who made a commit: its task when it is known, or else a name.
pub fn author(by: &Author, cx: &App) -> SharedString {
	match &by.task {
		Some((_, title)) => title.clone().into(),
		None if by.is_person => text::you(cx).into(),
		None => by.name.clone().into(),
	}
}

pub fn author_mark(by: &Author, size: f32, cx: &App) -> AnyElement {
	match by.agent {
		Some(agent) => agent_mark(look::mark(agent), size, false, cx).into_any_element(),
		None => icon(IconName::Person)
			.size(size)
			.color(cx.theme().text_3)
			.into_any_element(),
	}
}

impl Render for HistoryList {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let nothing = match &self.history {
			Some(Err(error)) => Some(text::say(error, cx)),
			Some(Ok(history)) if history.commits.is_empty() => Some(text::no_history(cx)),
			_ => None,
		};
		let rows = match nothing {
			Some(said) => quiet(said, cx).into_any_element(),
			None => list(
				self.list.clone(),
				cx.processor(|this, index, _, cx| this.item(index, cx)),
			)
			.size_full()
			.px(px(6.))
			.into_any_element(),
		};
		div()
			.id("history")
			.role(Role::List)
			.aria_label(text::history(cx))
			.size_full()
			.min_h_0()
			.key_context(ROWS)
			.track_focus(&self.focus)
			.on_action(cx.listener(|this, _: &PreviousRow, _, cx| this.step(false, cx)))
			.on_action(cx.listener(|this, _: &NextRow, _, cx| this.step(true, cx)))
			.on_action(cx.listener(|this, _: &FirstRow, _, cx| this.choose(0, cx)))
			.on_action(cx.listener(|this, _: &LastRow, _, cx| {
				let count = this.known().map_or(0, |history| history.commits.len());
				this.choose(count.saturating_sub(1), cx);
			}))
			.child(rows)
	}
}
