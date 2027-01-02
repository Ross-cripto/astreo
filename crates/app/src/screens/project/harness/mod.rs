//! The rules of a project and the agents that check them.
//!
//! Nothing here changes a rule: they are fixed, and they change by talking. What the person does
//! decide here is whether one may let more through, in [`softer_card`].

mod all;
mod empty;
mod front;
mod kind;
mod limits;
/// Also for the page of the settings and the conversations of the bots.
pub mod pieces;
mod show;
mod softer;
mod talk;

use std::collections::HashSet;

use astreo_engine::{
	Command, ProjectId, Softer, StoreError,
	limits::{Area, GuardrailId, Harness, Name, Scope},
};
use astreo_ui::{ActiveTheme, ButtonKind, IconName, TextExt, button, icon, pane};
use gpui::{
	App, Context, Div, Entity, FocusHandle, Focusable, Render, Role, ScrollHandle, StyleRefinement,
	Subscription, Window, div, prelude::*, px,
};

pub use softer::softer_card;

use super::project_bar;
use crate::{
	AppState, Changed, Screen,
	chrome::panes,
	state::ProjectPage,
	text::{failure::say_store, harness as text},
};
use pieces::{edge, note, rows as rows_of};
use talk::Talk;

/// How wide the harness is beside its conversation, and how wide its content gets without it.
const WIDTH: f32 = 540.;
/// The least that the conversation needs to be read.
const TALK: f32 = 320.;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Page {
	#[default]
	Front,
	/// Every guardrail, by kind.
	All,
	Kind {
		area: Area,
		/// The guardrail that the person touched to come here.
		from: Option<GuardrailId>,
	},
}

pub struct HarnessScreen {
	project: ProjectId,
	state: Entity<AppState>,
	page: Page,
	/// Where the harness is changed. Nothing until there is a bot to talk with.
	talk: Option<Entity<Talk>>,
	open_kinds: HashSet<Area>,
	open_rules: HashSet<GuardrailId>,
	front_scroll: ScrollHandle,
	all_scroll: ScrollHandle,
	kind_scroll: ScrollHandle,
	/// Of what is beside the conversation: the keyboard stays there when a page takes the place of
	/// another.
	focus: FocusHandle,
	_subscription: Subscription,
}

impl HarnessScreen {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription =
			cx.subscribe_in(
				&state,
				window,
				|this, state, event, window, cx| match event {
					Changed::Harness => {
						this.find_talk(window, cx);
						cx.notify();
					}
					Changed::Bot(_) => this.find_talk(window, cx),
					Changed::World | Changed::Time | Changed::Layout => cx.notify(),
					Changed::Screen => {
						let here = Screen::Project(this.project, ProjectPage::Harness);
						if state.read(cx).screen != here {
							this.leave_kind(cx);
						}
					}
					_ => {}
				},
			);
		let mut this = Self {
			project,
			state,
			page: Page::default(),
			talk: None,
			open_kinds: HashSet::new(),
			open_rules: HashSet::new(),
			front_scroll: ScrollHandle::new(),
			all_scroll: ScrollHandle::new(),
			kind_scroll: ScrollHandle::new(),
			focus: cx.focus_handle(),
			_subscription: subscription,
		};
		this.find_talk(window, cx);
		this
	}

	/// Where the person writes, if there is somebody to write to.
	pub fn writer(&self, cx: &App) -> Option<FocusHandle> {
		Some(self.talk.as_ref()?.focus_handle(cx))
	}

	pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
		if self.page == page {
			return;
		}
		self.leave_kind(cx);
		if let Page::Kind { area, from } = &page {
			self.open_rules.clear();
			self.kind_scroll = ScrollHandle::new();
			let harness = self.state.read(cx).harnesses.of(self.project);
			let at = harness.ok().and_then(|harness| {
				harness
					.in_area(*area)
					.position(|guardrail| Some(&guardrail.id) == from.as_ref())
			});
			if let Some(at) = at {
				// The title is the first.
				self.kind_scroll.scroll_to_item(at + 1);
			}
		}
		let area = match page {
			Page::Kind { area, .. } => Some(area),
			_ => None,
		};
		if let Some(talk) = &self.talk {
			talk.update(cx, |talk, cx| talk.set_area(area, cx));
		}
		self.page = page;
		cx.notify();
	}

	/// What is new stays marked while it is being read, and not after.
	fn leave_kind(&self, cx: &mut Context<Self>) {
		if let Page::Kind { area, .. } = self.page {
			let project = self.project;
			self.state
				.read(cx)
				.send(Command::SeeGuardrails { project, area });
		}
	}

	fn came_from(&self, id: &GuardrailId) -> bool {
		matches!(&self.page, Page::Kind { from, .. } if from.as_ref() == Some(id))
	}

	fn find_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.talk.is_none() && self.state.read(cx).helper().is_some() {
			let (project, state) = (self.project, self.state.clone());
			self.talk = Some(cx.new(|cx| Talk::new(project, state, window, cx)));
			cx.notify();
		}
	}

	/// The way back to where the person came from.
	fn bar(&self, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let (name, to) = match self.page {
			Page::Front => return None,
			Page::All => (crate::text::project::harness(cx), Page::Front),
			Page::Kind { .. } => (text::guardrails(cx), Page::All),
		};
		let back = div()
			.id("back")
			.role(Role::Button)
			.aria_label(name)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(28.))
			.pl(px(6.))
			.pr(px(9.))
			.rounded(px(7.))
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.shadow(edge(theme.accent, 2.)))
			.child(icon(IconName::ChevronLeft).size(13.))
			.child(name)
			.on_click(cx.listener(move |this, _, _, cx| this.go(to.clone(), cx)));
		Some(
			div()
				.flex_none()
				.flex()
				.items_center()
				.h(px(41.))
				.pl(px(10.))
				.pr(px(8.))
				.border_b_1()
				.border_color(theme.line_1)
				.child(back),
		)
	}

	/// The oldest change that waits for a yes and would be felt in this project.
	fn softer(&self, cx: &App) -> Option<Softer> {
		let waiting = &self.state.read(cx).harnesses.softer;
		let mut waiting = waiting.iter();
		waiting
			.find(|softer| softer.is_felt_in(self.project))
			.cloned()
	}

	fn harness(
		&self,
		harness: Result<Harness, StoreError>,
		width: f32,
		cx: &mut Context<Self>,
	) -> Div {
		let harness = match harness {
			Ok(harness) => harness,
			Err(error) => {
				let here = Scope::Project(self.project);
				return unreadable(&error, here, &self.state, cx).size_full();
			}
		};
		let softer = self.softer(cx);
		let page = match self.page {
			Page::Front => self.front(&harness, width, cx),
			Page::All => self.all(&harness, cx),
			Page::Kind { area, .. } => self.kind(&harness, area, cx),
		};
		div()
			.size_full()
			.min_h_0()
			.flex()
			.flex_col()
			.children(self.bar(cx))
			.children(softer.map(|softer| {
				div()
					.flex_none()
					.w_full()
					.max_w(px(WIDTH))
					.mx_auto()
					.pt(px(14.))
					.px(px(14.))
					.child(softer_card(&softer, &self.state, cx))
			}))
			.child(
				div()
					.flex_1()
					.min_h_0()
					.w_full()
					.max_w(px(WIDTH))
					.mx_auto()
					.child(page),
			)
	}
}

/// A harness that can't be read is never shown as one without rules. It can be repaired when it is
/// one of its guardrails that is not understood, and then it says what happens with each.
pub fn unreadable(error: &StoreError, scope: Scope, state: &Entity<AppState>, cx: &App) -> Div {
	const SHOWN: usize = 6;
	let theme = cx.theme();
	let (what, detail) = say_store(error, cx);
	let damaged = state.read(cx).harnesses.damaged.iter();
	let damaged: Vec<_> = damaged.filter(|it| it.is_felt_in(scope)).collect();
	let rest = damaged.len().saturating_sub(SHOWN);
	let rows = damaged.iter().take(SHOWN).map(|damaged| {
		let name = match &damaged.name {
			Some(name) => text::name_of(name, cx),
			None => text::nameless(cx).to_owned(),
		};
		let then = match &damaged.name {
			Some(Name::Starting(_)) => text::as_it_came(cx),
			_ => text::goes_away(cx),
		};
		div()
			.flex()
			.items_baseline()
			.gap(px(12.))
			.px(px(14.))
			.py(px(8.))
			.text_left()
			.type_size(13., 18.)
			.child(div().flex_1().min_w_0().truncate().child(name))
			.child(note(then, cx))
	});
	let list = (!damaged.is_empty()).then(|| {
		let more = (rest > 0).then(|| {
			let more = note(format!("+{rest}"), cx);
			div().px(px(14.)).py(px(8.)).text_left().child(more)
		});
		rows_of(rows.chain(more), cx)
			.w_full()
			.max_w(px(420.))
			.mt(px(12.))
	});
	let forgotten = match scope {
		Scope::Project(project) => {
			let all = &state.read(cx).harnesses;
			let (permissions, hosts) = (all.permissions.get(&project), all.hosts.get(&project));
			matches!(permissions, Some(Err(_))) || matches!(hosts, Some(Err(_)))
		}
		Scope::Everywhere => false,
	};
	let repair = (list.is_some() || forgotten).then(|| {
		let state = state.clone();
		div().mt(px(8.)).child(
			button("repair-harness", text::repair(cx))
				.kind(ButtonKind::Main)
				.height(28.)
				.on_click(move |_, _, cx| {
					state.read(cx).send(Command::RepairHarness(scope));
				}),
		)
	});
	div()
		.flex()
		.flex_col()
		.items_center()
		.justify_center()
		.gap(px(6.))
		.px(px(40.))
		.text_center()
		.child(icon(IconName::Warning).size(18.).color(theme.warn_ink))
		.child(
			div()
				.mt(px(4.))
				.type_size(14., 20.)
				.weight(600.)
				.child(text::unreadable(cx)),
		)
		// What can't be read says more than the error of the program that read it.
		.when(list.is_none(), |why| {
			why.child(
				div()
					.max_w(px(420.))
					.type_size(13., 19.)
					.text_color(theme.text_2)
					.child(detail.unwrap_or_else(|| what.into())),
			)
		})
		.children(list)
		.children(repair)
}

impl Render for HarnessScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let harness = state.harnesses.of(self.project);
		let sidebar = if state.sidebar_open { 256. } else { 0. };
		// What is around the panes takes the other eight.
		let room = f32::from(window.viewport_size().width) - sidebar - 8.;
		let width = match self.talk {
			Some(_) => (room - 6. - TALK).min(WIDTH),
			None => room.min(WIDTH),
		};
		let fill = StyleRefinement::default().size_full();
		let content = self.harness(harness, width, cx);
		let rules = pane(false, cx).track_focus(&self.focus).child(content);
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(project_bar(
				&self.state,
				self.project,
				ProjectPage::Harness,
				cx,
			))
			.child(match &self.talk {
				Some(talk) => panes()
					.child(
						div()
							.flex_1()
							.min_w_0()
							.h_full()
							.child(talk.clone().cached(fill)),
					)
					.child(rules.flex_none().w(px(width))),
				None => panes().child(rules.flex_1()),
			})
	}
}
