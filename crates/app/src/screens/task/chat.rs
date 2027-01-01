//! The conversation with the agent of a task.

use std::{collections::HashSet, sync::Arc};

use astreo_engine::{
	BoardCommand, Command, Conversation, Entry, Preview, Question, Ready, Step, Task, TaskId,
	TaskState, Work,
};
use astreo_ui::{
	ActiveTheme, Button, ButtonKind, HintAlign, HintSide, IconName, MONO, TextExt, Tone,
	agent_mark, button, card, chip, code_text, composer, counts, done_ring, file_path, icon,
	icon_button, inline_code, pane, pill,
};
use gpui::{
	AnyElement, App, Background, Bounds, Context, Div, Entity, ListAlignment, ListState, Pixels,
	Render, Role, Stateful, Subscription, Window, canvas, div, fill, img, linear_color_stop,
	linear_gradient, list, point, prelude::*, px, relative, rgb, size,
};

use super::{branch_name, changes::answers, live};
use crate::{
	AppState, Changed, look,
	text::{board as words, common, task as text},
};

pub struct Chat {
	task: TaskId,
	state: Entity<AppState>,
	conversation: Arc<Conversation>,
	list: ListState,
	/// Which pieces of work are open, by their place in the conversation.
	opened: HashSet<usize>,
	/// It has the whole window, so it keeps to a column that can be read.
	alone: bool,
	/// The open question is answered in the panel, under its line.
	question_in_panel: bool,
	/// It is one of several open side by side, inside a pane of its own.
	beside: bool,
	/// The option of the open question the keyboard is on.
	chosen: usize,
	/// The task as it was last drawn, to tell whether the world changed it.
	seen: Option<Arc<Task>>,
	_subscription: Subscription,
}

impl Chat {
	pub fn new(task: TaskId, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, move |this, _, event, cx| match event {
			Changed::Conversation(id) if *id == task => this.load(cx),
			Changed::World if this.beside => {
				let now = this.state.read(cx).world.task(this.task).cloned();
				if this.seen != now {
					// The step in hand is marked only while the task works.
					this.list.remeasure();
					this.seen = now;
					cx.notify();
				}
			}
			Changed::Changes(id) if this.beside && *id != task => {}
			Changed::World | Changed::Changes(_) => cx.notify(),
			_ => {}
		});
		let mut this = Self {
			task,
			state,
			conversation: Arc::default(),
			list: ListState::new(0, ListAlignment::Bottom, px(600.)),
			opened: HashSet::new(),
			alone: false,
			question_in_panel: false,
			beside: false,
			chosen: 0,
			seen: None,
			_subscription: subscription,
		};
		this.load(cx);
		this
	}

	/// The conversation as a piece of a pane that shows several tasks at once.
	pub fn beside(task: TaskId, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let mut this = Self::new(task, state, cx);
		this.beside = true;
		this.seen = this.state.read(cx).world.task(task).cloned();
		this
	}

	/// What waits for the person in this conversation and can be chosen with the keyboard: a plan,
	/// or a question with its options explained.
	fn asks(&self) -> Option<&Entry> {
		self.conversation
			.entries
			.iter()
			.rev()
			.map(|entry| &**entry)
			.find(|entry| match entry {
				Entry::Proposal(proposal) => proposal.approved.is_none(),
				Entry::Question(question) => {
					question.answer.is_none() && !question.details.is_empty()
				}
				_ => false,
			})
	}

	/// Moves to another option of the open question.
	pub fn choose(&mut self, option: impl FnOnce(usize) -> usize, cx: &mut Context<Self>) {
		let Some(Entry::Question(question)) = self.asks() else {
			return;
		};
		let last = question.options.len().saturating_sub(1);
		self.chosen = option(self.chosen).min(last);
		self.list.remeasure();
		cx.notify();
	}

	/// What enter does: approves the plan that waits, or answers with the option chosen.
	pub fn confirm(&mut self, cx: &mut Context<Self>) {
		let task = self.task;
		let command = match self.asks() {
			Some(Entry::Proposal(_)) => Command::Board(BoardCommand::Decide {
				task,
				approve: true,
			}),
			Some(Entry::Question(question)) => {
				let Some(option) = question.options.get(self.chosen) else {
					return;
				};
				Command::Answer {
					task,
					question: question.id,
					text: option.clone(),
				}
			}
			_ => return,
		};
		self.state.read(cx).send(command);
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let new = self.state.read(cx).conversation(self.task);
		let old = &self.conversation.entries;
		let same = old
			.iter()
			.zip(&new.entries)
			.take_while(|(a, b)| Arc::ptr_eq(a, b))
			.count();
		self.list.splice(same..old.len(), new.entries.len() - same);
		self.conversation = new;
		cx.notify();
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
		let Some(entry) = self.conversation.entries.get(index).cloned() else {
			return div().into_any_element();
		};
		let content = match &*entry {
			Entry::Person { text } => bubble(text, cx).into_any_element(),
			Entry::Agent { text } => said(text).into_any_element(),
			Entry::Work(work) => self.work(index, work, cx),
			Entry::Proposal(proposal) => {
				live::proposal(self.task, proposal, self.beside, &self.state, cx).into_any_element()
			}
			Entry::Question(question) if !question.details.is_empty() => {
				live::options(self.task, question, self.chosen, &self.state, cx).into_any_element()
			}
			Entry::Result { name, previews } => result(name, previews, cx).into_any_element(),
			Entry::Question(question) => self.question(question, cx).into_any_element(),
		};
		let row = div().pt(px(if index == 0 { 14. } else { 12. }));
		if self.beside {
			let last = index + 1 == self.conversation.entries.len();
			row.when(index > 0, |row| row.pt(px(13.)))
				.when(last, |row| row.pb(px(4.)))
				.pl(px(16.))
				.pr(px(20.))
				.child(content)
				.into_any_element()
		} else if self.alone {
			row.flex()
				.justify_center()
				.child(div().w_full().max_w(px(700.)).child(content))
				.into_any_element()
		} else {
			row.pl(px(18.))
				.pr(px(26.))
				.child(content)
				.into_any_element()
		}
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
		if work.seconds == 0 {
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
		let time = common::lasted(work.seconds, cx);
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
			.child(
				div()
					.text_color(theme.text_2)
					.child(text::worked(&time, cx)),
			)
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

	fn question(&self, question: &Question, cx: &App) -> Div {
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
						.text_size(px(12.))
						.text_color(theme.text_2)
						.child(icon(IconName::File).size(13.).color(theme.text_3))
						.child(name.to_owned())
						.child(
							div()
								.ml_auto()
								.child(icon(IconName::Open).size(13.).color(theme.text_3)),
						),
				)
				.child(
					div()
						.flex()
						.gap(px(12.))
						.mt(px(5.))
						.font_family(MONO)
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

	/// The end of the work: what there is to read and the step that follows.
	fn ready(&self, ready: Ready, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let fact = |id: &'static str| {
			div()
				.id(id)
				.role(Role::Button)
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(7.))
				.h(px(28.))
				.px(px(8.))
				.rounded(px(7.))
				.whitespace_nowrap()
				.hover(|style| style.bg(theme.fill_1))
		};
		let pull_request: Button = button("open-pull-request", text::open_pull_request(cx))
			.kind(ButtonKind::Main)
			.height(28.);
		self.column(
			card(cx)
				.flex()
				.items_center()
				.gap(px(2.))
				.h(px(44.))
				.pl(px(6.))
				.pr(px(8.))
				.child(
					fact("ready-files")
						.child(icon(IconName::Diff).color(theme.text_3))
						.child(text::files(ready.files, cx))
						.child(counts(ready.added, ready.removed, cx)),
				)
				.when(ready.unchecked > 0, |bar| {
					bar.child(
						fact("ready-unchecked")
							.child(icon(IconName::Warning).color(theme.warn_ink))
							.child(text::unchecked(ready.unchecked, cx)),
					)
				})
				.child(div().ml_auto().child(pull_request)),
		)
		.pt(px(14.))
	}

	/// What sits under the conversation, as wide as it reads well.
	fn column(&self, content: Div) -> Div {
		let row = div().flex_none();
		if self.alone {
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
				branch_name(branch, cx).when(changed > 0, |branch| {
					branch.child(div().text_color(theme.ok_ink).child(format!("+{changed}")))
				})
			});
		let mark = agent_mark(look::mark(agent), 13., false, cx).into_any_element();
		let model = self.conversation.model.clone();
		let working = task
			.as_ref()
			.is_some_and(|task| matches!(task.state, TaskState::Working { .. }));
		let placeholder = if self.beside && working {
			words::write_while_it_works(cx)
		} else {
			text::placeholder(cx)
		};
		let writer = composer(placeholder)
			.when(context.total > 0, |composer| {
				composer.context(context.share(), common::thousands(context.total))
			})
			.when(!model.is_empty(), |composer| {
				composer.child(pill("model", model, Some(mark), cx).ml(px(-4.)))
			})
			.children(branch)
			.action(
				icon_button("bring", IconName::Mention, text::bring(cx))
					.size(30., 14.)
					.key("@")
					.hint(HintSide::Above, HintAlign::Right),
			)
			.action(
				icon_button("dictate", IconName::Microphone, text::dictate(cx))
					.size(30., 14.)
					.hint(HintSide::Above, HintAlign::Right),
			)
			.action(
				icon_button("send", IconName::Enter, text::send(cx))
					.size(30., 14.)
					.radius(15.)
					.background(theme.fill_3)
					.color(theme.text_1)
					.hint(HintSide::Above, HintAlign::Right),
			);
		self.column(div().child(writer)).pt(px(26.)).pb(px(14.))
	}

	/// Where the open question is in the conversation, on a scale at the right.
	fn ruler(&self, cx: &App) -> impl IntoElement + use<> {
		const MARKS: usize = 12;
		let theme = cx.theme();
		let (line, accent) = (theme.line_3, theme.accent);
		let list = self.list.clone();
		let asked = self.conversation.entries.iter().rposition(
			|entry| matches!(&**entry, Entry::Question(asked) if asked.answer.is_none()),
		);
		canvas(
			|_, _, _| (),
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
		.top(px(44.))
		.bottom(px(150.))
		.w(px(9.))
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
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		// Side by side, the pane and its bar are of the screen that holds it, and what the person
		// is asked takes the place of the writer.
		let root = if self.beside {
			div().size_full().min_h_0().flex().flex_col()
		} else {
			pane(true, cx).size_full()
		};
		root.child(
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
		.when(!self.beside, |chat| {
			chat.child(self.ruler(cx))
				.children(self.conversation.ready.map(|ready| self.ready(ready, cx)))
		})
		.when(!self.beside || self.asks().is_none(), |chat| {
			chat.child(self.writer(cx))
		})
	}
}

fn bubble(text: &str, cx: &App) -> Div {
	div().flex().justify_end().child(
		div()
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
			.child(text.to_owned()),
	)
}

fn said(text: &str) -> Div {
	div()
		.max_w(px(620.))
		.type_size(14., 21.)
		.text_pretty()
		.child(text.to_owned())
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
			.text_size(px(12.))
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
					.children(outcome.as_ref().map(|outcome| {
						let tone = if outcome.good { Tone::Good } else { Tone::Bad };
						chip(outcome.text.clone(), tone, cx)
					}))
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
				.child(live::written(lines, cx))
				.into_any_element()
		}
		Step::Stopped { line } => row(IconName::Shield, theme.bad_ink, text::limit(cx))
			.child(inline_code(line.clone(), 12.5, cx).min_w_0().truncate())
			.child(tail().child(chip(text::stopped(cx), Tone::Bad, cx)))
			.into_any_element(),
	}
}

fn result(name: &str, previews: &[Preview], cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	div()
		.id("result")
		.flex()
		.items_end()
		.gap(px(8.))
		.children(previews.iter().map(|preview| {
			let sheet = || {
				div()
					.flex_none()
					.w(px(74.))
					.h(px(104.))
					.rounded(px(4.))
					.bg(theme.paper)
					.shadow(vec![
						gpui::BoxShadow::new(px(0.), px(0.), theme.line_2).spread_radius(px(1.)),
					])
			};
			match preview {
				Preview::Image(path) => sheet()
					.overflow_hidden()
					.child(img(path.clone()).size_full())
					.into_any_element(),
				Preview::Page { photo, lines } => page(sheet(), *photo, lines, cx),
			}
		}))
		.child(
			div()
				.pb(px(1.))
				.text_size(px(12.))
				.text_color(theme.text_3)
				.child(name.to_owned()),
		)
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
