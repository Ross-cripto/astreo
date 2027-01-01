//! The plan of a task, as a card of its conversation: what the agent wants to do, and the yes of
//! the person or what they would change.

use std::sync::Arc;

use astreo_engine::{
	Command, ReviewCommand, TaskId,
	plan::{Part, Plan, PlanState},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, Tone,
	button, card, chip, done_ring, icon, icon_button, piece, rich,
};
use gpui::{
	Context, Div, Entity, FocusHandle, Focusable, Render, Role, Subscription, Window, div,
	prelude::*, px,
};

use super::write;
use crate::{
	AppState, Changed, Screen,
	text::{board as words, review, task as text},
};

pub struct PlanCard {
	task: TaskId,
	state: Entity<AppState>,
	/// Where the keys go after writing about the plan.
	back: FocusHandle,
	plan: Option<Arc<Plan>>,
	/// It is in one of the panes side by side, from where a change is asked for in the conversation.
	beside: bool,
	/// Whether an approved plan shows all it says.
	open: bool,
	comment: Option<Comment>,
	_subscription: Subscription,
}

/// What the person is writing about the plan.
struct Comment {
	version: u32,
	/// None when it is about all of it.
	part: Option<usize>,
	field: Entity<Field>,
	_subscription: Subscription,
}

impl PlanCard {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		back: FocusHandle,
		beside: bool,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe(&state, move |this: &mut Self, state, event, cx| {
			if matches!(event, Changed::Review(id) if *id == task) {
				let plan = state.read(cx).review(task).plan.clone();
				if plan != this.plan {
					this.plan = plan;
					cx.notify();
				}
			}
		});
		let plan = state.read(cx).review(task).plan.clone();
		Self {
			task,
			state,
			back,
			plan,
			beside,
			open: false,
			comment: None,
			_subscription: subscription,
		}
	}

	/// The plan, unless it is so small that nobody has to read it.
	pub fn plan(&self) -> Option<&Plan> {
		self.plan
			.as_deref()
			.filter(|plan| plan.state != PlanState::Free)
	}

	pub fn waits(&self) -> bool {
		self.plan()
			.is_some_and(|plan| plan.state == PlanState::Waiting)
	}

	pub fn approve(&self, cx: &mut Context<Self>) {
		self.decide(|version| ReviewCommand::ApprovePlan { version }, cx);
	}

	fn decide(&self, command: impl FnOnce(u32) -> ReviewCommand, cx: &mut Context<Self>) {
		if let Some(plan) = self.plan() {
			let command = Command::Review(self.task, command(plan.version));
			self.state.read(cx).send(command);
		}
	}

	fn write(&mut self, part: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
		let Some(plan) = self.plan() else {
			return;
		};
		let version = plan.version;
		let placeholder = match part {
			Some(_) => review::part_placeholder(cx),
			None => review::plan_placeholder(cx),
		};
		let field = write::field(placeholder.to_owned(), window, cx);
		field.focus_handle(cx).focus(window, cx);
		let subscription =
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.send(window, cx),
				FieldEvent::Cancelled => this.stop_writing(window, cx),
				_ => {}
			});
		self.comment = Some(Comment {
			version,
			part,
			field,
			_subscription: subscription,
		});
		cx.notify();
	}

	fn stop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.comment = None;
		self.back.focus(window, cx);
		cx.notify();
	}

	fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(comment) = &self.comment else {
			return;
		};
		let text = comment.field.read(cx).text().trim().to_owned();
		if text.is_empty() {
			return;
		}
		let command = ReviewCommand::CommentPlan {
			version: comment.version,
			part: comment.part,
			text,
		};
		self.state
			.read(cx)
			.send(Command::Review(self.task, command));
		self.stop_writing(window, cx);
	}

	/// The comment being written, if it is about this.
	fn writing(&self, version: u32, part: Option<usize>, cx: &Context<Self>) -> Option<Div> {
		let comment = self
			.comment
			.as_ref()
			.filter(|comment| (comment.version, comment.part) == (version, part))?;
		let send = cx.listener(|this, _, window, cx| this.send(window, cx));
		let cancel = cx.listener(|this, _, window, cx| this.stop_writing(window, cx));
		Some(write::writing(
			&comment.field,
			review::send(cx),
			send,
			cancel,
			cx,
		))
	}

	fn head(&self, plan: &Plan, cx: &mut Context<Self>) -> gpui::AnyElement {
		let theme = cx.theme();
		let done = plan.parts.iter().filter(|part| part.done).count();
		let approved = plan.state == PlanState::Approved;
		let tail = if approved {
			(done > 0).then(|| {
				div()
					.text_size(px(12.))
					.text_color(theme.text_3)
					.child(text::done_of(done, plan.parts.len(), cx))
			})
		} else {
			let touches = plan
				.touches
				.iter()
				.map(|delicate| chip(review::touches(*delicate, cx), Tone::Warning, cx));
			Some(div().flex().gap(px(4.)).children(touches))
		};
		let head = div()
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(34.))
			.px(px(12.))
			.whitespace_nowrap()
			.child(icon(IconName::Tasks).color(theme.text_3))
			.child(div().weight(600.).child(text::plan(cx)))
			.child(
				div()
					.text_size(px(12.))
					.text_color(theme.text_3)
					.child(words::about_files(plan.files.len(), cx)),
			)
			.children(tail.map(|tail| tail.ml_auto()));
		if !approved {
			return head.into_any_element();
		}
		let chevron = if self.open {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		head.id("plan")
			.role(Role::Button)
			.aria_label(text::plan(cx))
			.aria_expanded(self.open)
			.tab_index(0)
			.rounded(px(9.))
			.hover(|style| style.bg(theme.fill_1))
			.focus_visible(|style| style.bg(theme.fill_1))
			.child(icon(chevron).size(12.).color(theme.text_3))
			.on_click(cx.listener(|this, _, _, cx| {
				this.open = !this.open;
				cx.notify();
			}))
			.into_any_element()
	}

	fn part(&self, index: usize, part: &Part, plan: &Plan, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let number = if part.done && plan.state == PlanState::Approved {
			done_ring(cx).into_any_element()
		} else {
			div()
				.type_size(13., 16.)
				.tabular()
				.text_color(theme.text_3)
				.child((index + 1).to_string())
				.into_any_element()
		};
		let can_comment = !self.beside && plan.state != PlanState::Approved;
		let comment = can_comment.then(|| {
			icon_button(
				("comment-part", index),
				IconName::Comment,
				review::comment_part(&part.what, cx),
			)
			.size(24., 13.)
			.radius(6.)
			.color(theme.text_3)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(cx.listener(move |this, _, window, cx| this.write(Some(index), window, cx)))
		});
		div()
			.border_t_1()
			.border_color(theme.line_1)
			.flex()
			.gap(px(10.))
			.px(px(12.))
			// Half a pixel up, where a browser puts the baseline of these two lines.
			.pt(px(6.5))
			.pb(px(7.5))
			.child(div().flex_none().w(px(14.)).pt(px(1.)).child(number))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(div().type_size(13., 17.).child(part.what.clone()))
					.when(!part.detail.is_empty(), |said| {
						said.child(
							div()
								.mt(px(1.))
								.type_size(12., 15.)
								.text_color(theme.text_3)
								.child(part.detail.clone()),
						)
					})
					.children(
						self.writing(plan.version, Some(index), cx)
							.map(|writing| writing.mt(px(8.)).mb(px(3.))),
					),
			)
			.children(comment.map(|comment| div().flex_none().mr(px(-4.)).child(comment)))
	}

	fn buttons(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
		let waits = plan.state == PlanState::Waiting;
		// Once the person has asked for something else, a yes is no longer what is expected.
		let yes = if plan.state == PlanState::Returned {
			ButtonKind::Flat
		} else {
			ButtonKind::Main
		};
		let task = self.task;
		div()
			.flex()
			.flex_wrap()
			.gap(px(6.))
			.child(
				button("approve", words::approve(cx))
					.kind(yes)
					.height(28.)
					.when(self.beside && waits, |button| button.key("⏎"))
					.on_click(cx.listener(|this, _, _, cx| this.approve(cx))),
			)
			.child(
				button("ask-change", words::ask_change(cx))
					.height(28.)
					.on_click(cx.listener(move |this, _, window, cx| {
						if this.beside {
							this.state
								.update(cx, |state, cx| state.open(Screen::Task(task), cx));
						} else {
							this.write(None, window, cx);
						}
					})),
			)
			.when(waits, |buttons| {
				buttons.child(
					button("not-now", words::not_now(cx))
						.kind(ButtonKind::Bare)
						.height(28.)
						.on_click(cx.listener(|this, _, _, cx| {
							this.decide(|version| ReviewCommand::LeavePlan { version }, cx);
						})),
				)
			})
	}
}

impl Render for PlanCard {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let Some(plan) = self
			.plan
			.clone()
			.filter(|plan| plan.state != PlanState::Free)
		else {
			return div();
		};
		let approved = plan.state == PlanState::Approved;
		let head = self.head(&plan, cx);
		let shown = card(cx).rounded(px(10.)).child(head);
		if approved && !self.open {
			return div().child(shown);
		}
		let parts: Vec<_> = plan
			.parts
			.iter()
			.enumerate()
			.map(|(index, part)| self.part(index, part, &plan, cx))
			.collect();
		let under = if approved {
			None
		} else {
			let content = self
				.writing(plan.version, None, cx)
				.unwrap_or_else(|| self.buttons(&plan, cx));
			Some(content.mt(px(13.)).pb(px(12.)))
		};
		let theme = cx.theme();
		let fact = |name: &'static str, said: &str| {
			(!said.is_empty()).then(|| {
				div()
					.border_t_1()
					.border_color(theme.line_1)
					.px(px(12.))
					.py(px(8.))
					.type_size(13., 19.)
					.text_color(theme.text_2)
					.child(rich([
						piece(format!("{name} ")).color(theme.text_3),
						piece(said.to_owned()),
					]))
			})
		};
		let proof = fact(review::proof(cx), &plan.proof).filter(|_| !self.beside);
		div()
			.child(
				shown
					.children(parts)
					.children(fact(words::leaves_alone(cx), &plan.leaves))
					.children(proof),
			)
			.children(under)
	}
}
