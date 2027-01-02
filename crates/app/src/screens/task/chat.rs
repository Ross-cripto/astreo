//! The conversation with the agent of a task.

use std::{
	cell::Cell,
	collections::{HashMap, HashSet},
	path::PathBuf,
	rc::Rc,
	sync::Arc,
};

use astreo_engine::{
	Called, Command, Conversation, Entry, Origin, Preview, Question, QuestionId, Said, Sent, Step,
	Task, TaskDraft, TaskId, TaskState, Work, Written, agent::Doing, plan::PlanState,
	reach::Beside,
};
use astreo_ui::{
	ActiveTheme, BotColor, Field, FieldEvent, HintAlign, HintSide, IconName, Markdown,
	MarkdownEvent, TextExt, Tone, agent_mark, bot, card, chip, code_text, composer, counts,
	done_ring, file_path, icon, icon_button, inline_code, mention_text, pane, tile,
};
use gpui::{
	AnyElement, App, Background, Bounds, Context, Div, ElementId, Entity, EventEmitter,
	FocusHandle, Focusable, ListAlignment, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
	Pixels, Render, Role, Subscription, Window, canvas, div, fill, img, linear_color_stop,
	linear_gradient, list, point, prelude::*, px, relative, rgb, size,
};

use super::{
	branch_name,
	changes::answers,
	halt::{self, is_at_work},
	live,
	model::model_menu,
	offer::Draft,
	plan::PlanCard,
	pull_request,
	remembered::remembered,
	result::result,
};
use crate::{
	AppState, Changed, Layer,
	bring::{self, Bring, mention},
	far, look,
	marks::{self, Mark},
	screens::project::harness::pieces::made,
	text::{agents, board as words, common, review, task as text},
};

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

	fn entry(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let decided_at = self.decided_at(cx);
		let plan_ends = decided_at.is_none() && self.plan.read(cx).plan().is_some();
		let Some(entry) = self.conversation.entries.get(index).cloned() else {
			return if plan_ends {
				self.row(index, true, self.plan.clone().into_any_element())
			} else {
				div().into_any_element()
			};
		};
		let content = match &*entry {
			Entry::Person { text } => {
				let review = self.state.read(cx).review(self.task);
				let said = match text.as_text().and_then(|text| review.sent.get(text)) {
					Some(sent) => self.sent(index, sent, cx),
					None => bubble(text, self.is_framed, cx),
				};
				let plan = (decided_at == Some(index)).then(|| self.plan.clone());
				div().children(plan).child(said).into_any_element()
			}
			Entry::Files { paths } => attached(paths, cx).into_any_element(),
			Entry::Agent { text } => self.said((index, 0), text, cx).into_any_element(),
			Entry::Called(called) => self.called(index, called, cx).into_any_element(),
			Entry::Work(work) => self.work(index, work, cx),
			Entry::Question(question) if !question.details.is_empty() => {
				let chosen = self.chosen(question);
				live::options(self.task, question, chosen, &self.state, cx).into_any_element()
			}
			Entry::Result {
				name,
				previews,
				paths,
			} => result(index, name, previews, paths, self.task, &self.state, cx).into_any_element(),
			Entry::Question(question) => self.question(question, cx).into_any_element(),
			Entry::Guardrail { area, name, tried } => {
				made(*area, name, *tried, cx).into_any_element()
			}
			Entry::Remembered { line, text } => {
				remembered(index, *line, text, &self.state, cx).into_any_element()
			}
		};
		let last = index + 1 == self.conversation.entries.len() + usize::from(plan_ends);
		self.row(index, last, content)
	}

	fn row(&self, index: usize, last: bool, content: AnyElement) -> AnyElement {
		let row = div().pt(px(if index == 0 || self.is_framed {
			14.
		} else {
			12.
		}));
		let entry = self.conversation.entries.get(index);
		let has_face = entry.is_some_and(|entry| matches!(&**entry, Entry::Called(_)));
		if self.is_framed {
			row.pl(px(54.))
				.pr(px(28.))
				.child(content)
				.into_any_element()
		} else if self.beside {
			row.when(index > 0, |row| row.pt(px(13.)))
				.when(last, |row| row.pb(px(4.)))
				.pl(px(if has_face { 54. } else { 16. }))
				.pr(px(20.))
				.child(content)
				.into_any_element()
		} else if self.alone {
			row.flex()
				.justify_center()
				.child(div().w_full().max_w(px(700.)).child(content))
				.into_any_element()
		} else {
			row.pl(px(if has_face { 54. } else { 18. }))
				.pr(px(26.))
				.child(content)
				.into_any_element()
		}
	}

	/// What the person sent from the review, shorter than what its agent gets.
	fn sent(&self, index: usize, sent: &Sent, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let quiet = || div().type_size(12., 18.).text_color(theme.text_2);
		let content =
			match sent {
				Sent::Approved => bubble_of(cx).child(review::plan_approved(cx)),
				Sent::Check(names) if names.is_empty() => {
					bubble_of(cx).child(review::check_this(cx))
				}
				Sent::Check(names) => bubble_of(cx)
					.child(quiet().child(review::check_these(cx)))
					.children(names.clone()),
				Sent::Comment { part, text } => bubble_of(cx)
					.children(part.clone().map(|part| quiet().child(part)))
					.child(text.clone()),
				Sent::Notes(notes) => bubble_of(cx).flex().flex_col().gap(px(8.)).children(
					notes.iter().enumerate().map(|(note, sent)| {
						let (path, (first, last)) = (sent.path.clone(), sent.lines);
						let name = path.rsplit('/').next().unwrap_or(&path);
						let lines = if first == last {
							format!("{name}:{first}")
						} else {
							format!("{name}:{first}-{last}")
						};
						let link = quiet()
							.id(("sent-note", index * 1000 + note))
							.role(Role::Link)
							.aria_label(path.clone())
							.tab_index(0)
							.mono()
							.truncate()
							.hover(|style| style.text_color(theme.text_1))
							.focus_visible(|style| style.text_color(theme.text_1))
							.child(lines)
							.on_click(cx.listener(move |_, _, _, cx| {
								cx.emit(ChatEvent::ReadChanges(Some(path.clone())));
							}));
						div().child(link).child(sent.text.clone())
					}),
				),
			};
		at_the_right(content)
	}

	fn said(&mut self, place: (usize, usize), text: &str, cx: &mut Context<Self>) -> Div {
		let view = self.said.entry(place).or_insert_with(|| {
			let view = cx.new(|cx| {
				let view = Markdown::new(text::copy_code(cx), cx).colors(look::answer_colors);
				let mut view = view.open_files();
				view.set_text(text, cx);
				view
			});
			cx.subscribe(&view, |_, _, event, cx| {
				let MarkdownEvent::OpenFile { path, line } = event;
				let path = path.to_string();
				cx.emit(match line {
					Some(line) => ChatEvent::OpenLine(path, *line),
					None => ChatEvent::OpenFile(path),
				});
			})
			.detach();
			view
		});
		div()
			.max_w(px(620.))
			.type_size(14., 21.)
			.text_pretty()
			.child(view.clone())
	}

	/// What an agent or a bot that was called answered, with its face at the left.
	fn called(&mut self, index: usize, called: &Called, cx: &mut Context<Self>) -> Div {
		let said: Vec<_> = called
			.said
			.iter()
			.enumerate()
			.map(|(piece, said)| match said {
				Said::Text(text) => self.said((index, piece), text, cx).into_any_element(),
				Said::Picture(preview) => picture(preview, cx).into_any_element(),
				Said::NotLooked(why) => div()
					.type_size(14., 21.)
					.text_color(cx.theme().text_3)
					.child(agents::not_looked_because(*why, cx))
					.into_any_element(),
			})
			.collect();
		with_face(("called", index), called, cx).children(said)
	}

	/// The agent that looks at the task now, where what it says will be.
	fn visiting(&self, cx: &App) -> Option<Div> {
		let desk = self.state.read(cx).desk(self.task);
		let visiting = desk.visit.as_ref()?;
		let doing = match &visiting.doing {
			Doing::Editing { path: what }
			| Doing::Running { line: what }
			| Doing::Looking { at: what }
			| Doing::Browsing { what }
			| Doing::Using { what } => what.as_str(),
			Doing::Thinking { .. } | Doing::Writing | Doing::Compacting => "",
		};
		let doing = match doing.lines().next().unwrap_or_default() {
			"" => agents::looks(cx).to_owned(),
			doing => doing.to_owned(),
		};
		let doing = div()
			.w_full()
			.truncate()
			.type_size(14., 21.)
			.text_color(cx.theme().text_3)
			.child(doing);
		let row = with_face("visiting", &visiting.who, cx).child(doing);
		let row = div().flex_none().pt(px(12.)).child(row);
		Some(if self.alone {
			div()
				.flex()
				.justify_center()
				.child(row.w_full().max_w(px(700.)))
		} else {
			row.pl(px(54.)).pr(px(26.))
		})
	}

	/// What the agent did in one go, in a line that opens.
	fn work(&self, index: usize, work: &Work, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let working = self
			.state
			.read(cx)
			.world
			.task(self.task)
			.is_some_and(|task| matches!(task.state, TaskState::Working { .. }));
		// Work still going on shows its steps, and has no time to sum up.
		if working && !work.ended {
			return div()
				.flex()
				.flex_col()
				.gap(px(2.))
				.children(work.steps.iter().map(|step| step_row(step, working, cx)))
				.into_any_element();
		}
		let open = self.opened.contains(&index);
		let chevron = if open {
			IconName::ChevronDown
		} else {
			IconName::ChevronRight
		};
		// What an agent remembers of another day comes without its time.
		let worked = match work.seconds {
			0 => text::worked_untimed(cx).to_owned(),
			seconds => text::worked(&common::lasted(seconds, cx), cx),
		};
		let line = div()
			.id(("work", index))
			.role(Role::Button)
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(6.))
			.h(px(24.))
			.ml(px(-4.))
			.pl(px(4.))
			.pr(px(8.))
			.rounded(px(6.))
			.text_color(theme.text_3)
			.hover(|style| style.bg(theme.fill_1))
			.child(icon(chevron).size(12.))
			.child(div().text_color(theme.text_2).child(worked))
			.when(work.files > 0, |line| {
				line.child(text::files(work.files, cx))
			})
			.on_click(cx.listener(move |this, _, _, cx| {
				if !this.opened.remove(&index) {
					this.opened.insert(index);
				}
				this.list.remeasure_items(index..index + 1);
				cx.notify();
			}));
		div()
			.child(div().flex().child(line))
			.when(open, |content| {
				content.child(
					div()
						.flex()
						.flex_col()
						.gap(px(2.))
						.pt(px(4.))
						.pb(px(2.))
						.pl(px(5.))
						.children(work.steps.iter().map(|step| step_row(step, working, cx))),
				)
			})
			.into_any_element()
	}

	fn question(&self, question: &Question, cx: &Context<Self>) -> Div {
		let theme = cx.theme();
		let about = question.about.as_ref().map(|about| {
			let (code, tokens) = look::code(&about.code);
			let code: gpui::SharedString = code.trim_start().to_owned().into();
			let cut = about.code.text.len() - code.len();
			let tokens: Vec<_> = tokens
				.into_iter()
				.map(|(range, token)| (range.start - cut..range.end - cut, token))
				.collect();
			let name = about.path.rsplit('/').next().unwrap_or(&about.path);
			let (path, number) = (about.path.clone(), about.number);
			// Taller than its icon, without making its row so.
			let open = icon_button(
				("open-about", question.id.0 as usize),
				IconName::Open,
				text::open_line(&path, number, cx),
			)
			.size(23., 13.)
			.radius(6.)
			.color(theme.text_3)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(cx.listener(move |_, _, _, cx| {
				cx.emit(ChatEvent::OpenLine(path.clone(), number));
			}));
			div()
				.pt(px(9.))
				.px(px(12.))
				.pb(px(10.))
				.border_b_1()
				.border_color(theme.line_1)
				.bg(theme.fill_1)
				.child(
					div()
						.flex()
						.items_center()
						.gap(px(6.))
						.small()
						.text_color(theme.text_2)
						.child(icon(IconName::File).size(13.).color(theme.text_3))
						.child(name.to_owned())
						.child(
							div()
								.ml_auto()
								.my(px(-5.))
								.mr(px(-5.))
								.debug_selector(|| "open-about".into())
								.child(open),
						),
				)
				.child(
					div()
						.flex()
						.gap(px(12.))
						.mt(px(5.))
						.mono()
						.type_size(12.5, 20.)
						.whitespace_nowrap()
						.overflow_hidden()
						.child(
							div()
								.text_color(theme.number)
								.child(about.number.to_string()),
						)
						.child(code_text(code, &tokens, cx)),
				)
		});
		let answer = match &question.answer {
			Some(answer) => Some(
				div()
					.mt(px(10.))
					.text_color(theme.text_2)
					.child(answer.clone())
					.into_any_element(),
			),
			None if self.question_in_panel => None,
			None => Some(
				div()
					.mt(px(10.))
					.child(answers(self.task, question, &self.state, cx))
					.into_any_element(),
			),
		};
		card(cx).overflow_hidden().children(about).child(
			div()
				.pt(px(11.))
				.px(px(12.))
				.pb(px(12.))
				.child(
					div()
						.type_size(14., 21.)
						.text_pretty()
						.child(question.text.clone()),
				)
				.children(answer),
		)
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

/// Room for what an agent or a bot says, with its face at the left.
fn with_face(id: impl Into<ElementId>, who: &Called, cx: &App) -> Div {
	let (shape, color) = (look::bot_shape(who.shape), BotColor(who.color));
	div()
		.relative()
		.flex()
		.flex_col()
		.items_start()
		.gap(px(12.))
		.child(
			div()
				.id(id)
				.absolute()
				.left(px(-38.))
				.top(px(-2.))
				.role(Role::Image)
				.aria_label(agents::named(&who.name, who.included, cx))
				.child(bot("face", shape, color, 25.)),
		)
}

/// What the person said. `is_airy` when it has the whole width of a column.
fn bubble(said: &Written, is_airy: bool, cx: &App) -> Div {
	let has_brought = said.has_brought();
	// The boxes of what was brought need room between the lines.
	let line = if has_brought || is_airy { 25. } else { 20. };
	let content = if has_brought {
		mention_text(mention::pieces(said, cx), 14., line).into_any_element()
	} else {
		mention::text_of(said).into_any_element()
	};
	at_the_right(
		bubble_of(cx)
			.when(is_airy, |bubble| bubble.max_w(px(500.)))
			.type_size(14., line)
			.child(content),
	)
}

fn at_the_right(bubble: Div) -> Div {
	div().flex().justify_end().child(bubble)
}

fn bubble_of(cx: &App) -> Div {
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
}

/// What an agent that was called shows, as wide as it reads well.
fn picture(preview: &Preview, cx: &App) -> Div {
	let theme = cx.theme();
	let ring = gpui::BoxShadow::new(px(0.), px(0.), theme.fill_3).spread_radius(px(1.));
	match preview {
		Preview::Image(path) => div().rounded(px(12.)).shadow(vec![ring]).child(
			img(far::picture(path, cx))
				.w(px(236.))
				.max_h(px(320.))
				.object_fit(gpui::ObjectFit::Cover)
				.rounded(px(12.)),
		),
		Preview::Page { .. } => div().child(self::preview(preview, cx)),
	}
}

/// What the person sent with their message, under it.
fn attached(paths: &[PathBuf], cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex()
		.flex_wrap()
		.justify_end()
		.gap(px(6.))
		.children(paths.iter().map(|path| {
			let name = path.file_name().unwrap_or(path.as_os_str());
			div()
				.max_w(px(280.))
				.flex()
				.items_center()
				.gap(px(6.))
				.h(px(24.))
				.px(px(8.))
				.rounded(px(7.))
				.bg(theme.bubble)
				.small()
				.text_color(theme.text_2)
				.child(icon(IconName::File).size(13.).color(theme.text_3))
				.child(
					div()
						.min_w_0()
						.truncate()
						.child(name.to_string_lossy().into_owned()),
				)
		}))
}

/// One thing the agent did: what, on what, and how it went.
/// `working` is whether the task is at it now, which marks the step of its plan in hand.
fn step_row(step: &Step, working: bool, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let row = |glyph: IconName, color, name: &'static str| {
		div()
			.flex()
			.items_center()
			.gap(px(8.))
			.min_h(px(24.))
			.child(icon(glyph).color(color))
			.child(div().flex_none().weight(550.).child(name))
	};
	let tail = || {
		div()
			.ml_auto()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.tabular()
			.small()
			.text_color(theme.text_3)
	};
	match step {
		Step::Plan { steps } => {
			let done = steps.iter().filter(|step| step.done).count();
			div()
				.child(
					row(IconName::Tasks, theme.text_3, text::plan(cx)).child(
						div()
							.text_color(theme.text_3)
							.child(text::done_of(done, steps.len(), cx)),
					),
				)
				.child(
					div()
						.flex()
						.flex_col()
						.gap(px(2.))
						.mt(px(4.))
						.ml(px(6.))
						.pl(px(15.))
						.py(px(2.))
						.border_l_1()
						.border_color(theme.line_2)
						.children(steps.iter().enumerate().map(|(index, step)| {
							let current = working
								&& !step.done
								&& steps[..index].iter().all(|step| step.done);
							let ring = if step.done {
								done_ring(cx).into_any_element()
							} else if current {
								live::current_ring(cx).into_any_element()
							} else {
								div()
									.flex_none()
									.size(px(14.))
									.rounded_full()
									.border_1()
									.border_color(theme.line_3)
									.into_any_element()
							};
							div()
								.flex()
								.items_center()
								.gap(px(8.))
								.h(px(24.))
								.text_color(if current { theme.text_1 } else { theme.text_3 })
								.child(ring)
								.child(step.text.clone())
						})),
				)
				.into_any_element()
		}
		Step::Edit {
			path,
			added,
			removed,
			seconds,
		} => {
			let (folder, name) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
			row(IconName::Pencil, theme.text_3, text::edit(cx))
				.child(file_path(folder, name, cx))
				.child(
					tail()
						.child(counts(*added, *removed, cx))
						.child(common::seconds(*seconds, cx)),
				)
				.into_any_element()
		}
		Step::Command {
			line,
			outcome,
			seconds,
		} => row(IconName::Terminal, theme.text_3, text::terminal(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				tail()
					.children(
						outcome
							.as_ref()
							.filter(|outcome| !outcome.text.is_empty())
							.map(|outcome| {
								let tone = if outcome.good { Tone::Good } else { Tone::Bad };
								chip(outcome.text.clone(), tone, cx)
							}),
					)
					.child(common::seconds(*seconds, cx)),
			)
			.into_any_element(),
		Step::Look {
			files,
			searches,
			seconds,
		} => {
			let (glyph, name, what) = if files.is_empty() {
				(IconName::Search, text::search(cx), searches)
			} else {
				(IconName::File, text::read(cx), files)
			};
			let what = match &what[..] {
				[only] if searches.is_empty() || files.is_empty() => only.clone(),
				_ => text::looked(files.len(), searches.len(), cx),
			};
			row(glyph, theme.text_3, name)
				.child(quiet(what, cx))
				.child(tail().child(common::seconds(*seconds, cx)))
				.into_any_element()
		}
		Step::Web { what, seconds } => row(IconName::Globe, theme.text_3, text::web(cx))
			.child(quiet(what.clone(), cx))
			.child(tail().child(common::seconds(*seconds, cx)))
			.into_any_element(),
		Step::Other {
			title,
			outcome,
			seconds,
		} => row(IconName::Box, theme.text_3, text::tool(cx))
			.child(quiet(title.clone(), cx))
			.child(
				tail()
					.children(
						outcome
							.as_ref()
							.filter(|outcome| !outcome.text.is_empty())
							.map(|outcome| {
								let tone = if outcome.good { Tone::Good } else { Tone::Bad };
								chip(outcome.text.clone(), tone, cx)
							}),
					)
					.child(common::seconds(*seconds, cx)),
			)
			.into_any_element(),
		Step::Search {
			query,
			places,
			files,
			seconds,
		} => row(IconName::Search, theme.text_3, words::search(cx))
			.child(inline_code(query.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(words::places(*places, *files, cx)),
			)
			.child(tail().child(common::seconds(*seconds, cx)))
			.into_any_element(),
		Step::Tests {
			line,
			passed,
			failed,
			seconds,
		} => row(IconName::Terminal, theme.text_3, text::terminal(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(
				tail()
					.when(*failed > 0, |tail| {
						tail.child(chip(words::failed(*failed, cx), Tone::Bad, cx))
					})
					.child(chip(words::passed(*passed, cx), Tone::Good, cx))
					// A test run takes whole seconds more often than not.
					.child(if seconds.fract() == 0. {
						common::lasted(*seconds as u64, cx)
					} else {
						common::seconds(*seconds, cx)
					}),
			)
			.into_any_element(),
		Step::Writing { path, added, lines } => {
			let (folder, name) = path.split_at(path.rfind('/').map_or(0, |at| at + 1));
			let head = row(IconName::Pencil, theme.text_3, text::edit(cx))
				.child(file_path(folder, name, cx))
				.child(tail().child(live::writing(*added, cx)));
			div()
				.flex()
				.flex_col()
				.gap(px(13.))
				.child(head)
				.when(!lines.is_empty(), |it| it.child(live::written(lines, cx)))
				.into_any_element()
		}
		Step::Stopped { line } => row(IconName::Shield, theme.bad_ink, text::limit(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(tail().child(chip(text::stopped(cx), Tone::Bad, cx)))
			.into_any_element(),
	}
}

fn quiet(what: String, cx: &App) -> Div {
	div()
		.min_w_0()
		.truncate()
		.text_color(cx.theme().text_2)
		.child(what)
}

/// Something an agent made, small and on paper.
pub fn preview(preview: &Preview, cx: &App) -> AnyElement {
	let theme = cx.theme();
	let sheet = div()
		.flex_none()
		.w(px(74.))
		.h(px(104.))
		.rounded(px(4.))
		.bg(theme.paper)
		.shadow(vec![
			gpui::BoxShadow::new(px(0.), px(0.), theme.line_2).spread_radius(px(1.)),
		]);
	match preview {
		Preview::Image(path) => sheet
			.overflow_hidden()
			.child(img(far::picture(path, cx)).size_full())
			.into_any_element(),
		Preview::Page { photo, lines } => page(sheet, *photo, lines, cx),
	}
}

fn page(sheet: Div, photo: bool, lines: &[u8], cx: &App) -> AnyElement {
	let ink = cx.theme().ink;
	let bar = |width: f32, height: Pixels, color: gpui::Hsla| {
		div().w(relative(width)).h(height).bg(color)
	};
	let picture: Background = linear_gradient(
		160.,
		linear_color_stop(rgb(0xd9a066), 0.),
		linear_color_stop(rgb(0xa65f3a), 1.),
	);
	sheet
		.p(px(8.))
		.flex()
		.flex_col()
		.gap(px(5.))
		.child(bar(0.6, px(4.), ink).rounded(px(1.)))
		.when(photo, |page| {
			page.child(div().h(px(30.)).rounded(px(2.)).bg(picture))
		})
		.children(
			lines
				.iter()
				.map(|width| bar(f32::from(*width) / 100., px(2.), ink.opacity(0.55 * ink.a))),
		)
		.into_any_element()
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
