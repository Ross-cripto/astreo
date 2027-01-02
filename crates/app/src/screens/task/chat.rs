//! The conversation with the agent of a task.

use std::{
	cell::Cell,
	collections::{HashMap, HashSet},
	rc::Rc,
	sync::Arc,
};

use astreo_engine::{
	Command, Conversation, Entry, Origin, Question, QuestionId, Said, Sent, Task, TaskDraft,
	TaskId, TaskState, Written, plan::PlanState, reach::Beside,
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, Markdown, TextExt, agent_mark,
	composer, icon_button, pane, tile,
};
use gpui::{
	App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, ListAlignment,
	ListState, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Render, Subscription, Window,
	canvas, div, fill, list, point, prelude::*, px, size,
};

use super::{
	branch_name,
	halt::{self, is_at_work},
	model::model_menu,
	offer::Draft,
	plan::PlanCard,
	pull_request,
};
use crate::{
	AppState, Changed, Layer,
	bring::{self, Bring, mention},
	look,
	marks::{self, Mark},
	text::{board as words, common, task as text},
};

mod entries;

pub use entries::preview;

pub enum ChatEvent {
	/// The person wants to read the changes: all, or one file.
	ReadChanges(Option<String>),
	ReadAudit,
	/// One line of a file: in the changes if it changed, and among the files if not.
	OpenLine(String, u32),
	/// A file as it is, among the files.
	OpenFile(String),
}

pub struct Chat {
	task: TaskId,
	state: Entity<AppState>,
	conversation: Arc<Conversation>,
	list: ListState,
	/// The views of what the agent said, by its place in the conversation and, for an agent that
	/// was called, the piece of what it said. Each keeps what it has read of its message and what
	/// is selected in it.
	said: HashMap<(usize, usize), Entity<Markdown>>,
	/// Which pieces of work are open, by their place in the conversation.
	opened: HashSet<usize>,
	/// It has the whole window, so it keeps to a column that can be read.
	alone: bool,
	/// The open question is answered in the panel, under its line.
	question_in_panel: bool,
	/// It is one of several open side by side, inside a pane of its own.
	beside: bool,
	plan: Entity<PlanCard>,
	/// What would leave to a project of others.
	offer: Option<Draft>,
	/// Where the ruler was last drawn.
	ruler: Rc<Cell<Bounds<Pixels>>>,
	/// The option the keyboard is on, and of which question.
	chosen: Option<(QuestionId, usize)>,
	/// The task as it was last drawn, to tell whether the world changed it.
	seen: Option<Arc<Task>>,
	/// What the person is writing. It stays there while they look at another task.
	field: Entity<Field>,
	bring: Entity<Bring>,
	send_focus: FocusHandle,
	/// It is on its own, with the name of its task, and not beside the panel.
	is_framed: bool,
	_subscriptions: [Subscription; 4],
}

impl Focusable for Chat {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.field.focus_handle(cx)
	}
}

impl EventEmitter<ChatEvent> for Chat {}

impl Chat {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::placeholder(cx))
				.label(text::placeholder(cx))
				.type_size(14., 20.)
				.rows(1, 10)
				.enter_sends()
				.triggers("@/")
		});
		let bring =
			cx.new(|cx| Bring::new(state.clone(), field.clone(), Beside::Task(task), window, cx));
		let subscriptions = [
			cx.observe_in(&bring, window, |this: &mut Self, bring, window, cx| {
				if bring.update(cx, |bring, cx| bring.goes_now(cx)) {
					this.say(window, cx);
				}
				cx.notify();
			}),
			cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
				Changed::Conversation(id) if *id == task => this.load(cx),
				Changed::World => {
					this.name_field(cx);
					let now = this.state.read(cx).world.task(this.task).cloned();
					if !this.beside {
						cx.notify();
					} else if this.seen != now {
						// The step in hand is marked only while the task works.
						this.list.remeasure();
						this.seen = now;
						cx.notify();
					}
				}
				Changed::Changes(id) if this.beside && *id != task => {}
				Changed::Changes(_) => cx.notify(),
				Changed::Desk(id) | Changed::Review(id) if *id == task => cx.notify(),
				Changed::Pull(id) if *id == task => cx.notify(),
				Changed::Writers | Changed::Usage => cx.notify(),
				Changed::Memory => {
					this.list.remeasure();
					cx.notify();
				}
				Changed::Settings => {
					// The code in it may be of another size.
					this.list.remeasure();
					this.name_field(cx);
				}
				_ => {}
			}),
			cx.subscribe_in(&state, window, move |this, _, event, window, cx| {
				match event {
					Changed::Pull(id) if *id == task => this.follow_offer(window, cx),
					// It can be written in two places: on its screen and among others.
					Changed::Start | Changed::Screen => this.follow_draft(window, cx),
					_ => {}
				}
			}),
			cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
				FieldEvent::Sent => this.say(window, cx),
				FieldEvent::Changed => {
					let text = mention::written(this.field.read(cx).pieces());
					this.keep_draft(text, cx);
					cx.notify();
				}
				_ => {}
			}),
		];
		let back = field.focus_handle(cx);
		let plan = cx.new(|cx| PlanCard::new(task, state.clone(), back, false, window, cx));
		let mut this = Self {
			task,
			state,
			conversation: Arc::default(),
			// The last row is for the plan that is not decided yet.
			list: ListState::new(1, ListAlignment::Bottom, px(600.)),
			said: HashMap::new(),
			opened: HashSet::new(),
			alone: false,
			question_in_panel: false,
			beside: false,
			plan,
			offer: None,
			ruler: Rc::default(),
			chosen: None,
			seen: None,
			field,
			bring,
			send_focus: cx.focus_handle().tab_index(0).tab_stop(true),
			is_framed: false,
			_subscriptions: subscriptions,
		};
		this.load(cx);
		this.follow_offer(window, cx);
		this.follow_draft(window, cx);
		this
	}

	/// Shows what was being written.
	fn follow_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let draft = state.task_drafts(self.task).find_map(|draft| match draft {
			TaskDraft::Message(text) => Some(text.clone()),
			_ => None,
		});
		let draft = draft.unwrap_or_default();
		if mention::written(self.field.read(cx).pieces()) != draft {
			let pieces = mention::pieces(&draft, cx);
			self.field
				.update(cx, |field, cx| field.set_pieces(pieces, window, cx));
		}
	}

	fn keep_draft(&self, text: Written, cx: &mut Context<Self>) {
		let task = self.task;
		self.state.update(cx, |state, _| {
			state.set_task_draft(task, TaskDraft::Message(text))
		});
	}

	fn follow_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let offer = self.state.read(cx).pull(self.task).offer.clone();
		self.offer = Draft::follow(self.offer.take(), offer, window, cx);
	}

	/// The conversation as a piece of a pane that shows several tasks at once.
	pub fn beside(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let mut this = Self::new(task, state, window, cx);
		this.beside = true;
		let state = this.state.clone();
		let back = this.field.focus_handle(cx);
		this.plan = cx.new(|cx| PlanCard::new(task, state, back, true, window, cx));
		this.seen = this.state.read(cx).world.task(task).cloned();
		this.name_field(cx);
		this
	}

	fn placeholder(&self, cx: &App) -> &'static str {
		let works = |task: &Arc<Task>| matches!(task.state, TaskState::Working { .. });
		if self.beside && self.state.read(cx).world.task(self.task).is_some_and(works) {
			words::write_while_it_works(cx)
		} else {
			text::placeholder(cx)
		}
	}

	fn name_field(&mut self, cx: &mut Context<Self>) {
		let placeholder = self.placeholder(cx);
		self.field
			.update(cx, |field, cx| field.set_placeholder(placeholder, cx));
	}

	/// The question that waits for the person with its options explained.
	fn asks(&self) -> Option<&Question> {
		self.conversation
			.entries
			.iter()
			.rev()
			.find_map(|entry| match &**entry {
				Entry::Question(question)
					if question.answer.is_none() && !question.details.is_empty() =>
				{
					Some(question)
				}
				_ => None,
			})
	}

	/// The message with which the person decided about the plan, which goes right over it.
	fn decided_at(&self, cx: &App) -> Option<usize> {
		let state = self.plan.read(cx).plan()?.state;
		if matches!(state, PlanState::Waiting | PlanState::Later) {
			return None;
		}
		let review = self.state.read(cx).review(self.task);
		self.conversation.entries.iter().rposition(|entry| {
			matches!(&**entry, Entry::Person { text } if matches!(
				text.as_text().and_then(|text| review.sent.get(text)),
				Some(Sent::Approved | Sent::Comment { .. })
			))
		})
	}

	/// Whether the person has to choose something, in the place of the writer.
	fn asks_now(&self, cx: &App) -> bool {
		self.plan.read(cx).waits() || self.asks().is_some()
	}

	/// What the keyboard is on in a question: its first option, until the person moves in it.
	fn chosen(&self, question: &Question) -> usize {
		let chosen = self.chosen.filter(|(of, _)| *of == question.id);
		chosen.map_or(0, |(_, option)| option)
	}

	/// Moves to another option of the open question.
	pub fn choose(&mut self, option: impl FnOnce(usize) -> usize, cx: &mut Context<Self>) {
		let Some(question) = self.asks() else {
			return;
		};
		let last = question.options.len().saturating_sub(1);
		let chosen = option(self.chosen(question)).min(last);
		self.chosen = Some((question.id, chosen));
		self.list.remeasure();
		cx.notify();
	}

	/// What enter does: approves the plan that waits, or answers with the option chosen.
	pub fn confirm(&mut self, cx: &mut Context<Self>) {
		if self.plan.read(cx).waits() {
			self.plan.update(cx, |plan, cx| plan.approve(cx));
		} else if let Some(question) = self.asks()
			&& let Some(option) = question.options.get(self.chosen(question))
		{
			self.state.read(cx).send(Command::Answer {
				task: self.task,
				question: question.id,
				text: option.clone(),
			});
		}
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let new = self.state.read(cx).conversation(self.task);
		let old = &self.conversation.entries;
		let same = old
			.iter()
			.zip(&new.entries)
			.take_while(|(a, b)| Arc::ptr_eq(a, b))
			.count();
		// A message that is still arriving keeps its view and its row, so nothing jumps.
		let kept = old[same..]
			.iter()
			.zip(&new.entries[same..])
			.take_while(|(a, b)| {
				matches!(
					(&***a, &***b),
					(Entry::Agent { .. }, Entry::Agent { .. })
						| (Entry::Called(_), Entry::Called(_))
				)
			})
			.count();
		self.list.remeasure_items(same..same + kept);
		self.list
			.splice(same + kept..old.len(), new.entries.len() - same - kept);
		self.said.retain(|(index, piece), view| {
			let text = match new.entries.get(*index).map(|entry| &**entry) {
				Some(Entry::Agent { text }) => text,
				Some(Entry::Called(called)) => match called.said.get(*piece) {
					Some(Said::Text(text)) => text,
					_ => return false,
				},
				_ => return false,
			};
			view.update(cx, |view, cx| view.set_text(text, cx));
			true
		});
		self.conversation = new;
		cx.notify();
	}

	fn say(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if !self.bring.update(cx, |bring, cx| bring.may_go(cx)) {
			return;
		}
		let text = self.bring.read(cx).written(cx);
		if text.is_empty() {
			return;
		}
		let task = self.task;
		self.state.read(cx).send(Command::Say { task, text });
		self.keep_draft(Written::default(), cx);
		self.field.update(cx, |field, cx| field.clear(window, cx));
		self.list.scroll_to_end();
	}

	pub fn set_place(&mut self, alone: bool, question_in_panel: bool, cx: &mut Context<Self>) {
		if (self.alone, self.question_in_panel) != (alone, question_in_panel) {
			(self.alone, self.question_in_panel) = (alone, question_in_panel);
			// Lines break at other words, and the question gains or loses its answers.
			self.list.remeasure();
			cx.notify();
		}
	}

	/// The way to the pull request of the task, and how that one does.
	fn pull_request(&self, cx: &Context<Self>) -> Option<Div> {
		let state = self.state.read(cx);
		let task = state.world.task(self.task)?;
		let project = state.world.project(task.project)?;
		let pull = state.pull(self.task);
		let at_work = halt::is_at_work(&state.desk(self.task));
		if let Some(offer) = &self.offer
			&& pull.step.is_none()
			&& !at_work
		{
			let card = offer.card(self.task, pull.trouble.as_ref(), &self.state, cx);
			return Some(self.column(card).pt(px(14.)));
		}
		let line = pull_request::Line {
			task: self.task,
			branch: task.branch.as_deref().unwrap_or_default(),
			ready: self.conversation.ready,
			pull: &pull,
			at_work,
			of_others: project.origin == Origin::Others,
			focus: &self.send_focus,
		};
		let row = pull_request::row(&line, &self.state, &cx.entity(), cx)?;
		Some(self.column(row).pt(px(14.)))
	}

	/// Why the agent is not working, if something is in the way.
	fn halted(&self, cx: &App) -> Option<Div> {
		let state = self.state.read(cx);
		let agent = state.world.task(self.task)?.agent;
		let row = halt::row(self.task, agent, &state.desk(self.task), &self.state, cx)?;
		Some(self.column(row).pt(px(14.)))
	}

	/// What sits under the conversation, as wide as it reads well.
	fn column(&self, content: Div) -> Div {
		let row = div().flex_none();
		if self.is_framed {
			row.pl(px(54.)).pr(px(28.)).child(content)
		} else if self.alone {
			row.flex()
				.justify_center()
				.child(content.w_full().max_w(px(720.)))
		} else {
			row.px(px(28.)).child(content)
		}
	}

	fn writer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let task = state.world.task(self.task).cloned();
		let changed = state.changes(self.task).files.len();
		let agent = task.as_ref().map(|task| task.agent).unwrap_or_default();
		let context = self.conversation.context;
		let branch = task
			.as_ref()
			.and_then(|task| task.branch.clone())
			.map(|branch| {
				let branch = branch_name(branch, cx)
					.h_full()
					.min_w_0()
					.flex_shrink_1()
					.flex_grow_1()
					.flex_basis(px(80.))
					.when(changed > 0, |branch| {
						let count = div().flex_none().text_color(theme.ok_ink);
						branch.child(count.child(format!("+{changed}")))
					});
				// Without room for a few of its letters it goes to a second line, which is not seen.
				div()
					.flex_1()
					.min_w_0()
					.h(px(18.))
					.overflow_hidden()
					.flex()
					.flex_wrap()
					.child(div().h_full())
					.child(branch)
			});
		let mark = agent_mark(look::mark(agent), 13., false, cx).into_any_element();
		let model = self.conversation.model.clone();
		// What is written while it works is sent, and with nothing written it can be stopped.
		let stops = is_at_work(&state.desk(self.task)) && self.field.read(cx).text().is_empty();
		let writer = composer(self.placeholder(cx))
			.field(&self.field)
			.when(context.total > 0 && !self.is_framed, |composer| {
				composer.context(context.share(), common::thousands(context.total))
			})
			.when(!model.is_empty(), |composer| {
				let menu = model_menu(self.task, &self.state, model.into(), mark, cx);
				let place = div().ml(px(-4.)).debug_selector(|| "task-model".into());
				composer.child(place.child(menu))
			})
			.children(branch.filter(|_| !self.is_framed))
			.map(|composer| bring::actions(composer, &self.bring, cx))
			.action(
				if stops {
					icon_button("stop", IconName::Stop, text::stop(cx)).key("esc")
				} else {
					icon_button("send", IconName::Enter, text::send(cx))
				}
				.size(30., 14.)
				.radius(15.)
				.background(theme.fill_3)
				.color(theme.text_1)
				.hint(HintSide::Above, HintAlign::Right)
				.on_click(cx.listener(move |this, _, window, cx| {
					if stops {
						this.state.read(cx).send(Command::Stop(this.task));
					} else {
						this.say(window, cx);
					}
				})),
			);
		let (above, below) = match (self.bring.read(cx).is_open(), self.is_framed) {
			(true, _) => (8., if self.is_framed { 22. } else { 14. }),
			(false, true) => (8., 22.),
			(false, false) => (26., 14.),
		};
		let writer = bring::lit_by_files(div(), cx)
			.child(writer)
			.children(marks::mark(Mark::Composer, 0, cx));
		self.column(writer).pt(px(above)).pb(px(below))
	}

	/// What is over the conversation when it is on its own.
	fn frame(&self, cx: &App) -> Option<Div> {
		let theme = cx.theme();
		let world = &self.state.read(cx).world;
		let task = world.task(self.task)?;
		let project = world.project(task.project)?;
		Some(
			div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(8.))
				.h(px(41.))
				.px(px(14.))
				.border_b_1()
				.border_color(theme.line_1)
				.text_color(theme.text_2)
				.child(tile(look::tile(project.look), 18.))
				.child(project.name.clone())
				.child(div().text_color(theme.text_3).child("/"))
				.child(agent_mark(look::mark(task.agent), 15., false, cx))
				.child(
					div()
						.min_w_0()
						.truncate()
						.weight(600.)
						.text_color(theme.text_1)
						.child(task.title.clone()),
				),
		)
	}

	#[cfg(feature = "sample")]
	pub fn set_framed(&mut self, cx: &mut Context<Self>) {
		self.is_framed = true;
		self.list.remeasure();
		cx.notify();
	}

	#[cfg(feature = "sample")]
	pub fn field(&self) -> &Entity<Field> {
		&self.field
	}

	/// Where the open question is in the conversation, on a scale at the right.
	fn ruler(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		const MARKS: usize = 12;
		let theme = cx.theme();
		let (line, accent) = (theme.line_3, theme.accent);
		let list = self.list.clone();
		let asked = self.conversation.entries.iter().rposition(
			|entry| matches!(&**entry, Entry::Question(asked) if asked.answer.is_none()),
		);
		let place = self.ruler.clone();
		let marks = canvas(
			move |bounds, _, _| place.set(bounds),
			move |bounds, _, window, _| {
				let lit = asked
					.map(|index| (place_in(&list, index) * (MARKS - 1) as f32).round() as usize);
				let step = (bounds.size.height - px(2.)) / (MARKS - 1) as f32;
				for index in 0..MARKS {
					let (width, color) = if lit == Some(index) {
						(px(9.), accent)
					} else {
						(px(6.), line)
					};
					let mark = Bounds::new(
						point(bounds.right() - width, bounds.top() + step * index as f32),
						size(width, px(2.)),
					);
					window.paint_quad(fill(mark, color).corner_radii(px(1.)));
				}
			},
		)
		.absolute()
		.right(px(7.))
		.top_0()
		.bottom_0()
		.w(px(9.));
		div()
			.absolute()
			.right_0()
			.top(px(44.))
			.bottom(px(150.))
			.w(px(20.))
			.cursor_pointer()
			.child(marks)
			.on_mouse_down(
				MouseButton::Left,
				cx.listener(move |this, event: &MouseDownEvent, _, cx| {
					this.look_at(event.position.y, asked, cx);
				}),
			)
			.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
				if event.dragging() {
					this.look_at(event.position.y, None, cx);
				}
			}))
	}

	/// Goes to the part of the conversation that is at this height of the ruler, or to what the
	/// mark there is of.
	fn look_at(&mut self, y: Pixels, marked: Option<usize>, cx: &mut Context<Self>) {
		let ruler = self.ruler.get();
		let at = ((y - ruler.top()) / ruler.size.height.max(px(1.))).clamp(0., 1.);
		let marked = marked.filter(|index| (place_in(&self.list, *index) - at).abs() < 0.05);
		let (view, content) = (
			self.list.viewport_bounds().size.height,
			self.list.content_height(),
		);
		let top = match marked {
			Some(index) => self.list.item_top(index) - view * 0.25,
			None => content * at - view * 0.5,
		};
		let top = top.min(content - view).max(px(0.));
		self.list.set_offset_from_scrollbar(point(px(0.), -top));
		cx.notify();
	}
}

/// How far down the conversation an entry starts, from 0 to 1.
fn place_in(list: &ListState, index: usize) -> f32 {
	let (view, content) = (list.viewport_bounds().size.height, list.content_height());
	// A short conversation sits at the bottom, over the writer.
	let space = (view - content).max(px(0.));
	let height = view.max(content).max(px(1.));
	((space + list.item_top(index)) / height).clamp(0., 1.)
}

impl Render for Chat {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		self.bring_to_send(window, cx);
		let settings = matches!(self.state.read(cx).layer, Some(Layer::Settings(_)));
		// Side by side, the pane and its bar are of the screen that holds it, and what the person
		// is asked takes the place of the writer.
		let root = if self.beside {
			div().size_full().min_h_0().flex().flex_col()
		} else {
			pane(!settings && !marks::is_touring(cx), cx).size_full()
		};
		let writes = !self.beside || !self.asks_now(cx);
		let menu = self
			.column(div().min_h_0().flex().flex_col().child(self.bring.clone()))
			.flex_shrink_1()
			.min_h_0()
			.flex()
			.flex_col()
			.when(self.bring.read(cx).is_open(), |menu| menu.pt(px(14.)));
		bring::takes_files(root, &self.bring)
			.children(self.frame(cx).filter(|_| self.is_framed))
			.child(
				list(
					self.list.clone(),
					cx.processor(|this, index, _, cx| {
						div()
							.w_full()
							.child(this.entry(index, cx))
							.into_any_element()
					}),
				)
				.flex_1()
				.min_h_0(),
			)
			.when(!self.beside && !self.is_framed, |chat| {
				chat.child(self.ruler(cx))
			})
			.children(self.visiting(cx))
			.children(self.halted(cx))
			.when(!self.beside && !self.is_framed, |chat| {
				chat.children(self.pull_request(cx))
			})
			.when(writes, |chat| chat.child(menu).child(self.writer(cx)))
	}
}

impl Chat {
	/// Brings the keyboard to the button that sends the pull request, once it is in the window,
	/// when the person asked to open it from somewhere else: a second Enter then sends it.
	fn bring_to_send(&self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		if self.beside || state.to_send != Some(self.task) {
			return;
		}
		let pull = state.pull(self.task);
		let sends = (self.conversation.ready).is_some()
			&& !halt::is_at_work(&state.desk(self.task))
			&& (pull.opened.is_none() || pull.unsent)
			&& pull.step.is_none()
			&& pull.trouble.is_none()
			&& self.offer.is_none();
		if !sends && self.conversation.entries.is_empty() {
			// What there is to send has not come yet.
			return;
		}
		let (state, button) = (self.state.clone(), self.send_focus.clone());
		window.defer(cx, move |window, cx| {
			// Only once: the person may go somewhere else in the screen. And never later, when an
			// Enter of something they are writing would send it.
			if state.update(cx, |state, _| state.to_send.take()).is_some() && sends {
				button.focus(window, cx);
			}
		});
	}
}
