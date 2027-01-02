//! The conversation where the harness of a project is made and changed, with the helper.

use std::{collections::HashMap, sync::Arc};

use astreo_engine::{
	Command, Conversation, Entry, ProjectId,
	bots::Helping,
	limits::{Area, Name},
	reach::Beside,
};
use astreo_ui::{
	ActiveTheme, BotColor, Field, FieldEvent, HintAlign, HintSide, IconName, Markdown, TextExt,
	bot, composer, icon, icon_button, pane, sheen,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, ListAlignment, ListState,
	Render, Subscription, Window, div, list, prelude::*, px,
};

use super::pieces::{area_icon, made};
use crate::{
	AppState, Changed,
	actions::{StopAgent, TASK},
	bring::{self, Bring},
	look,
	screens::bots::{
		snag::trouble,
		writer::{self, bubble},
	},
	text::{bots, harness as text, task},
};

pub struct Talk {
	pub(super) project: ProjectId,
	pub(super) state: Entity<AppState>,
	conversation: Arc<Conversation>,
	/// The kind of guardrail the person is looking at, which is what they talk about.
	area: Option<Area>,
	/// The heading and, after it, what was said.
	list: ListState,
	said: HashMap<usize, Entity<Markdown>>,
	/// What goes on after the last thing that was said.
	now: Helping,
	field: Entity<Field>,
	bring: Entity<Bring>,
	/// It goes as soon as what was pasted in it is there.
	is_going: bool,
	_subscriptions: [Subscription; 3],
}

impl Focusable for Talk {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl Talk {
	pub fn new(
		project: ProjectId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::dont_want(cx))
				.label(text::dont_want(cx))
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let beside = Beside::Project(project);
		let helper = state.read(cx).helper();
		let bring = cx
			.new(|cx| Bring::new(state.clone(), field.clone(), beside, window, cx).read_by(helper));
		let subscriptions = [
			cx.observe_in(&bring, window, |this: &mut Self, _, window, cx| {
				if std::mem::take(&mut this.is_going) {
					this.say(window, cx);
				}
				cx.notify();
			}),
			cx.subscribe(&state, |this: &mut Self, _, event, cx| match event {
				Changed::Harness => {
					this.load(cx);
					this.name_field(cx);
				}
				Changed::World | Changed::Bot(_) => cx.notify(),
				// What it is stuck for can be over.
				Changed::Writers | Changed::Usage => {
					this.list.remeasure();
					cx.notify();
				}
				Changed::Settings => this.name_field(cx),
				_ => {}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.say(window, cx),
				FieldEvent::Changed => cx.notify(),
				_ => {}
			}),
		];
		let mut this = Self {
			project,
			state,
			conversation: Arc::default(),
			area: None,
			list: ListState::new(1, ListAlignment::Bottom, px(600.)),
			said: HashMap::new(),
			now: Helping::Idle,
			field,
			bring,
			is_going: false,
			_subscriptions: subscriptions,
		};
		this.load(cx);
		this.name_field(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let now = state.helping(self.project);
		let new = state.harness_talk(self.project);
		if now != self.now {
			let at = self.conversation.entries.len() + 1;
			let rows = |now: &Helping| usize::from(*now != Helping::Idle);
			self.list.splice(at..at + rows(&self.now), rows(&now));
			self.now = now;
			cx.notify();
		}
		if Arc::ptr_eq(&new, &self.conversation) {
			return;
		}
		let old = &self.conversation.entries;
		let same = old
			.iter()
			.zip(&new.entries)
			.take_while(|(a, b)| Arc::ptr_eq(a, b))
			.count();
		self.list
			.splice(same + 1..old.len() + 1, new.entries.len() - same);
		self.said.retain(|index, view| {
			match new.entries.get(*index).and_then(|entry| entry.said()) {
				Some(text) => {
					view.update(cx, |view, cx| view.set_text(&text, cx));
					true
				}
				None => false,
			}
		});
		self.conversation = new;
		cx.notify();
	}

	pub fn set_area(&mut self, area: Option<Area>, cx: &mut Context<Self>) {
		if self.area != area {
			self.area = area;
			self.list.remeasure_items(0..1);
			self.name_field(cx);
			cx.notify();
		}
	}

	fn name_field(&mut self, cx: &mut Context<Self>) {
		let placeholder = self.placeholder(cx);
		self.field
			.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
	}

	/// Nobody said anything and there are only the guardrails that Astreo comes with.
	fn is_new(&self, cx: &App) -> bool {
		let harness = self.state.read(cx).harnesses.of(self.project);
		self.conversation.entries.is_empty()
			&& self.now == Helping::Idle
			&& harness.is_ok_and(|harness| {
				let mut guardrails = harness.guardrails.iter();
				guardrails.all(|guardrail| matches!(guardrail.name, Name::Starting(_)))
			})
	}

	fn placeholder(&self, cx: &App) -> &'static str {
		match self.area {
			None if self.is_new(cx) => text::tell_helper(cx),
			Some(_) => text::want_changed(cx),
			None => text::dont_want(cx),
		}
	}

	fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let bring = self.bring.read(cx);
		if bring.is_waiting() {
			self.is_going = true;
			return;
		}
		let text = bring.written(cx);
		if text.is_empty() {
			return;
		}
		let project = self.project;
		self.state
			.read(cx)
			.send(Command::SayOfHarness { project, text });
		self.field.update(cx, |field, cx| field.clear(window, cx));
		self.list.scroll_to_end();
	}

	fn row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let content = match index.checked_sub(1) {
			None => self.heading(cx),
			Some(index) if index < self.conversation.entries.len() => self.entry(index, cx),
			Some(_) => self.going_on(cx),
		};
		div()
			.w_full()
			.pt(px(if index == 0 { 14. } else { 16. }))
			.pl(px(58.))
			.pr(px(28.))
			.flex()
			.justify_center()
			.child(content.w_full().max_w(px(680.)))
			.into_any_element()
	}

	fn going_on(&self, cx: &App) -> Div {
		match &self.now {
			Helping::Idle => div(),
			Helping::Thinking { doing } => {
				let doing = match doing.as_str() {
					"" => bots::thinking(cx).to_owned(),
					doing => doing.to_owned(),
				};
				let line = div()
					.max_w(px(620.))
					.type_size(14., 21.)
					.text_color(cx.theme().text_3)
					.child(sheen(div().truncate().child(doing)));
				self.spoken(line, cx)
			}
			Helping::Stuck { why, .. } => {
				let project = self.project;
				let again = move |state: &AppState| state.send(Command::RetryOfHarness(project));
				self.spoken(trouble(why, Some(again), &self.state, cx), cx)
			}
		}
	}

	/// What is talked about.
	fn heading(&self, cx: &App) -> Div {
		let (glyph, name) = match self.area {
			Some(area) => (area_icon(area), text::area(area, cx).to_owned()),
			None => {
				let project = self.state.read(cx).world.project(self.project);
				let name = project.map_or("", |project| &project.name);
				(IconName::Cycle, text::harness_of(name, cx))
			}
		};
		div()
			.flex()
			.items_center()
			.justify_center()
			.gap(px(5.))
			.type_size(12., 18.)
			.text_color(cx.theme().text_2)
			.child(icon(glyph).size(13.))
			.child(name)
	}

	fn entry(&mut self, index: usize, cx: &mut Context<Self>) -> Div {
		let Some(entry) = self.conversation.entries.get(index).cloned() else {
			return div();
		};
		match &*entry {
			Entry::Person { text } => bubble(text, cx),
			Entry::Agent { text } => {
				let said = self.said(index, text, cx);
				self.spoken(said, cx)
			}
			Entry::Guardrail { area, name, tried } => {
				self.spoken(made(*area, name, *tried, cx), cx)
			}
			Entry::Called(called) => {
				let said = self.said(index, &called.text(), cx);
				let (shape, color) = (look::bot_shape(called.shape), BotColor(called.color));
				beside(bot(("called", index), shape, color, 25.), said)
			}
			// What it does to make them shows where the whole of its conversation is.
			Entry::Files { .. }
			| Entry::Work(_)
			| Entry::Result { .. }
			| Entry::Remembered { .. }
			| Entry::Question(_) => div(),
		}
	}

	fn said(&mut self, index: usize, text: &str, cx: &mut Context<Self>) -> Div {
		let view = self.said.entry(index).or_insert_with(|| {
			cx.new(|cx| {
				let mut view = Markdown::new(task::copy_code(cx), cx);
				view.set_text(text, cx);
				view
			})
		});
		div()
			.max_w(px(620.))
			.type_size(14., 21.)
			.text_pretty()
			.child(view.clone())
	}

	/// Something that the helper says, with its face beside it.
	fn spoken(&self, what: Div, cx: &App) -> Div {
		let state = self.state.read(cx);
		match state.helper().and_then(|bot| state.world.bot(bot)) {
			Some(bot) => beside(look::bot(bot, 25., true), what),
			None => div().relative().child(what),
		}
	}

	fn writer(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let model = state.helper().and_then(|bot| {
			let inside = state.inside(bot);
			let name = Some(self.conversation.model.clone()).filter(|name| !name.is_empty());
			let now = inside.agent.zip(name.or_else(|| inside.model.clone()));
			writer::model(bot, now, &self.state, cx)
		});
		let works = matches!(self.now, Helping::Thinking { .. });
		let stops = works && self.field.read(cx).is_empty();
		let go = if stops {
			icon_button("stop", IconName::Stop, task::stop(cx)).key("esc")
		} else {
			icon_button("send", IconName::Enter, task::send(cx))
		};
		let writer = composer(self.placeholder(cx))
			.field(&self.field)
			.children(model)
			.map(|composer| bring::actions(composer, &self.bring, cx))
			.action(
				go.size(30., 14.)
					.radius(15.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(move |this, _, window, cx| {
						if stops {
							this.stop(cx);
						} else {
							this.say(window, cx);
						}
					})),
			);
		let above = if self.bring.read(cx).is_open() {
			8.
		} else {
			16.
		};
		column(bring::lit_by_files(div(), cx).child(writer))
			.pt(px(above))
			.pb(px(14.))
	}

	fn stop(&self, cx: &App) {
		let state = self.state.read(cx);
		state.send(Command::StopOfHarness(self.project));
	}
}

impl Render for Talk {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let is_new = self.is_new(cx);
		let said = match is_new {
			true => self.nothing_yet(cx).into_any_element(),
			false => list(
				self.list.clone(),
				cx.processor(|this, index, _, cx| this.row(index, cx)),
			)
			.flex_1()
			.min_h_0()
			.into_any_element(),
		};
		let menu = column(div().min_h_0().flex().flex_col().child(self.bring.clone()))
			.flex_shrink_1()
			.min_h_0()
			.when(self.bring.read(cx).is_open(), |menu| menu.pt(px(14.)));
		bring::takes_files(pane(true, cx), &self.bring)
			.key_context(TASK)
			.on_action(cx.listener(|this, _: &StopAgent, _, cx| this.stop(cx)))
			.size_full()
			.child(said)
			.children(is_new.then(|| self.fears(cx)))
			.child(menu)
			.child(self.writer(cx))
	}
}

/// What sits under the conversation, as wide as it reads well.
pub(super) fn column(content: Div) -> Div {
	div()
		.flex_none()
		.flex()
		.justify_center()
		.px(px(28.))
		.child(content.w_full().min_w_0().max_w(px(720.)))
}

/// What someone says, with their face at the left.
fn beside(face: impl IntoElement, what: Div) -> Div {
	let face = div().absolute().left(px(-38.)).top(px(-2.)).child(face);
	div().relative().child(face).child(what)
}
