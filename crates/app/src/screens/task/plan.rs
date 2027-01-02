//! The plan of a task, as a card of its conversation: what the agent wants to do, and the yes of
//! the person or what they would change.

use std::sync::Arc;

use astreo_engine::{
	Command, ReviewCommand, TaskDraft, TaskId,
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
	/// What the part it is about says, which finds it in another version of the plan. None when it is
	/// about all of it.
	part: Option<String>,
	field: Entity<Field>,
	_subscription: Subscription,
}

impl PlanCard {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		back: FocusHandle,
		beside: bool,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe_in(
			&state,
			window,
			move |this, state, event, window, cx| match event {
				Changed::Review(id) if *id == task => {
					let plan = state.read(cx).review(task).plan.clone();
					if plan != this.plan {
						this.plan = plan;
						cx.notify();
					}
				}
				Changed::Start => this.resume(window, cx),
				_ => {}
			},
		);
		let plan = state.read(cx).review(task).plan.clone();
		let mut this = Self {
			task,
			state,
			back,
			plan,
			beside,
			open: false,
			comment: None,
			_subscription: subscription,
		};
		this.resume(window, cx);
		this
	}

	/// Goes on with what was being written when Astreo closed.
	fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.beside || self.comment.is_some() {
			return;
		}
		let state = self.state.read(cx);
		let draft = state.task_drafts(self.task).find_map(|draft| match draft {
			TaskDraft::Plan { part, text } => Some((part.clone(), text.clone())),
			_ => None,
		});
		if let Some((part, text)) = draft {
			self.comment(part, &text, window, cx);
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
		let part = part.and_then(|part| Some(plan.parts.get(part)?.what.clone()));
		// What was written and not sent goes to what is pressed now.
		let text = self.comment.take();
		let text = text.map_or_else(String::new, |comment| comment.field.read(cx).text());
		let field = self.comment(part, &text, window, cx);
		field.focus_handle(cx).focus(window, cx);
		self.keep_draft(&field, cx);
	}

	fn comment(
		&mut self,
		part: Option<String>,
		text: &str,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Entity<Field> {
		let placeholder = match part {
			Some(_) => review::part_placeholder(cx),
			None => review::plan_placeholder(cx),
		};
		let field = write::field(placeholder.to_owned(), window, cx);
		field.update(cx, |field, cx| field.set_text(text, window, cx));
		let subscription =
			cx.subscribe_in(
				&field,
				window,
				|this, field, event, window, cx| match event {
					FieldEvent::Sent => this.send(window, cx),
					FieldEvent::Cancelled => this.stop_writing(window, cx),
					FieldEvent::Changed => this.keep_draft(field, cx),
					_ => {}
				},
			);
		self.comment = Some(Comment {
			part,
			field: field.clone(),
			_subscription: subscription,
		});
		cx.notify();
		field
	}

	fn keep_draft(&self, field: &Entity<Field>, cx: &mut Context<Self>) {
		let part = self
			.comment
			.as_ref()
			.and_then(|comment| comment.part.clone());
		let text = field.read(cx).text();
		self.set_draft(part, text, cx);
	}

	fn set_draft(&self, part: Option<String>, text: String, cx: &mut Context<Self>) {
		let task = self.task;
		self.state.update(cx, |state, _| {
			state.set_task_draft(task, TaskDraft::Plan { part, text });
		});
	}

	fn stop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.comment = None;
		self.set_draft(None, String::new(), cx);
		self.back.focus(window, cx);
		cx.notify();
	}

	/// Which part of the plan is being written about. About all of it when that part is not there
	/// any more.
	fn commented(&self, plan: &Plan) -> Option<usize> {
		let part = self.comment.as_ref()?.part.as_ref()?;
		plan.parts.iter().position(|other| other.what == *part)
	}

	fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let (Some(comment), Some(plan)) = (&self.comment, self.plan()) else {
			return;
		};
		let text = comment.field.read(cx).text().trim().to_owned();
		if text.is_empty() {
			return;
		}
		let command = ReviewCommand::CommentPlan {
			version: plan.version,
			part: self.commented(plan),
			text,
		};
		self.state
			.read(cx)
			.send(Command::Review(self.task, command));
		self.stop_writing(window, cx);
	}

	/// The comment being written, if it is about this.
	fn writing(&self, plan: &Plan, part: Option<usize>, cx: &Context<Self>) -> Option<Div> {
		let comment = self.comment.as_ref()?;
		if self.commented(plan) != part {
			return None;
		}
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
				div().small().text_color(theme.text_3).child(text::done_of(
					done,
					plan.parts.len(),
					cx,
				))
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
					.small()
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
						self.writing(plan, Some(index), cx)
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
				.writing(&plan, None, cx)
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

#[cfg(all(test, feature = "sample"))]
mod tests {
	use astreo_engine::{Data, Engine, Update, sample};
	use gpui::{TestAppContext, VisualTestContext};

	use super::*;

	const TASK: TaskId = TaskId(1);

	fn card(
		state: &Entity<AppState>,
		cx: &mut TestAppContext,
	) -> (Entity<PlanCard>, VisualTestContext) {
		let state = state.clone();
		let (card, cx) = cx.add_window_view(|window, cx| {
			let back = cx.focus_handle();
			PlanCard::new(TASK, state, back, false, window, cx)
		});
		(card, cx.clone())
	}

	fn hear(plan: &Plan, state: &Entity<AppState>, cx: &mut VisualTestContext) {
		let review = astreo_engine::Review {
			plan: Some(Arc::new(plan.clone())),
			..Default::default()
		};
		state.update(cx, |state, cx| {
			state.apply(Update::Review(TASK, Arc::new(review)), cx);
		});
		cx.run_until_parked();
	}

	#[gpui::test]
	fn what_is_written_of_a_plan_is_not_lost(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		let (engine, _updates) = Engine::start(Data::default());
		let state = cx.new(|cx| AppState::new(engine, cx));
		let (card_, mut window) = card(&state, cx);
		let cx = &mut window;
		let mut plan = sample::plan();
		hear(&plan, &state, cx);
		let written = |card: &Entity<PlanCard>, cx: &mut VisualTestContext| {
			card.read_with(cx, |card, cx| {
				let text = card.comment.as_ref().unwrap().field.read(cx).text();
				(card.commented(card.plan().unwrap()), text)
			})
		};
		card_.update_in(cx, |card, window, cx| card.write(Some(0), window, cx));
		cx.run_until_parked();
		cx.simulate_input("By height");
		card_.update_in(cx, |card, window, cx| card.write(Some(1), window, cx));
		assert_eq!(written(&card_, cx), (Some(1), "By height".into()));

		// The agent writes the plan again while the person writes about it.
		plan.version += 1;
		plan.parts.swap(0, 1);
		hear(&plan, &state, cx);
		assert_eq!(written(&card_, cx), (Some(0), "By height".into()));

		let (again, mut window) = card(&state, cx);
		assert_eq!(written(&again, &mut window), (Some(0), "By height".into()));
		plan.parts.remove(0);
		hear(&plan, &state, cx);
		assert_eq!(written(&card_, cx), (None, "By height".into()));
		card_.update_in(cx, |card, window, cx| card.send(window, cx));
		let drafts = state.read_with(cx, |state, _| state.task_drafts(TASK).count());
		assert_eq!(drafts, 0);
	}
}
