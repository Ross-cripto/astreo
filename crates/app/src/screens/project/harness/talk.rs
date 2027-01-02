//! The conversation where the harness of a project is made and changed.
//!
//! It is there only while the state has one for the project: see `AppState::harness_talk`.

use std::{collections::HashMap, sync::Arc};

use astreo_engine::{Command, Conversation, Entry, ProjectId, limits::Area};
use astreo_ui::{
	ActiveTheme, AgentMark, Field, FieldEvent, HintAlign, HintSide, IconName, Markdown, TextExt,
	agent_mark, composer, icon, icon_button, pane, pill,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, ListAlignment, ListState,
	Render, Subscription, Window, div, list, prelude::*, px,
};

use super::pieces::{area_icon, made};
use crate::{
	AppState, Changed,
	bring::mention::text_of,
	look,
	text::{harness as text, task},
};

pub struct Talk {
	project: ProjectId,
	state: Entity<AppState>,
	conversation: Arc<Conversation>,
	/// The kind of guardrail the person is looking at, which is what they talk about.
	area: Option<Area>,
	/// The heading and, after it, what was said.
	list: ListState,
	said: HashMap<usize, Entity<Markdown>>,
	field: Entity<Field>,
	_subscriptions: [Subscription; 2],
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
		let subscriptions = [
			cx.subscribe(&state, |this: &mut Self, _, event, cx| match event {
				Changed::Harness => this.load(cx),
				Changed::World => cx.notify(),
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
			field,
			_subscriptions: subscriptions,
		};
		this.load(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let Some(new) = self.state.read(cx).harness_talk(self.project) else {
			return;
		};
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
		self.said.retain(
			|index, view| match new.entries.get(*index).map(|entry| &**entry) {
				Some(Entry::Agent { text }) => {
					view.update(cx, |view, cx| view.set_text(text, cx));
					true
				}
				_ => false,
			},
		);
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

	fn placeholder(&self, cx: &App) -> &'static str {
		match self.area {
			Some(_) => text::want_changed(cx),
			None => text::dont_want(cx),
		}
	}

	fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let text = self.field.read(cx).text().trim().to_owned();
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
			Some(index) => self.entry(index, cx),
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
			Entry::Person { text } => bubble(text_of(text), cx),
			Entry::Agent { text } => {
				let said = self.said(index, text, cx);
				self.spoken(said, cx)
			}
			Entry::Guardrail { area, name, tried } => {
				self.spoken(made(*area, name, *tried, cx), cx)
			}
			// What it does to make them shows where the whole of its conversation is.
			Entry::Called(_)
			| Entry::Files { .. }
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

	/// Something that Ayudante says, with its face beside it. It is always the first bot.
	fn spoken(&self, what: Div, cx: &App) -> Div {
		let bot = self.state.read(cx).world.bots.first();
		div()
			.relative()
			.children(bot.map(|bot| {
				div()
					.absolute()
					.left(px(-38.))
					.top(px(-2.))
					.child(look::bot(bot, 25., true))
			}))
			.child(what)
	}

	fn writer(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let model = self.conversation.model.clone();
		let mark = agent_mark(AgentMark::Claude, 13., false, cx).into_any_element();
		let field = self.field.clone();
		let writer = composer(self.placeholder(cx))
			.field(&self.field)
			.when(!model.is_empty(), |composer| {
				composer.child(pill("model", model, Some(mark), cx).ml(px(-4.)))
			})
			.action(
				icon_button("bring", IconName::Mention, task::bring(cx))
					.size(30., 14.)
					.key("@")
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(move |_, window, cx| {
						field.update(cx, |field, cx| field.insert_text("@", window, cx));
						field.focus_handle(cx).focus(window, cx);
					}),
			)
			.action(
				icon_button("dictate", IconName::Microphone, task::dictate(cx))
					.size(30., 14.)
					.hint(HintSide::Above, HintAlign::Right),
			)
			.action(
				icon_button("send", IconName::Enter, task::send(cx))
					.size(30., 14.)
					.radius(15.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.say(window, cx))),
			);
		div()
			.flex_none()
			.flex()
			.justify_center()
			.px(px(28.))
			.pt(px(16.))
			.pb(px(14.))
			.child(div().w_full().max_w(px(720.)).child(writer))
	}
}

impl Render for Talk {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		pane(true, cx)
			.size_full()
			.child(
				list(
					self.list.clone(),
					cx.processor(|this, index, _, cx| this.row(index, cx)),
				)
				.flex_1()
				.min_h_0(),
			)
			.child(self.writer(cx))
	}
}

fn bubble(text: String, cx: &App) -> Div {
	div().flex().justify_end().child(
		div()
			.min_w_0()
			.max_w(px(440.))
			.mt(px(8.))
			.mb(px(4.))
			.px(px(16.))
			.py(px(10.))
			.rounded(px(18.))
			.rounded_br(px(6.))
			.bg(cx.theme().bubble)
			.type_size(14., 20.)
			.text_pretty()
			.child(text),
	)
}
