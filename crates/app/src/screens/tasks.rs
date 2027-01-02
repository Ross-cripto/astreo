//! Several tasks side by side, each with its conversation, which follows live. Which ones, and in
//! what order, the engine keeps.

mod pane;

use std::collections::HashMap;

use astreo_engine::{BoardCommand, Command, SideBySide, Task, TaskId, TaskState};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, agent_mark, icon, menu, menu_item,
	pane as frame,
};
use gpui::{
	AppContext, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, Render, Role,
	StyleRefinement, Subscription, Window, div, prelude::*, px,
};

use self::pane::{DraggedPane, TaskPane};
use crate::{
	AppState, Changed, Screen,
	chrome::{panes, top_bar},
	look,
	text::board as words,
};

pub struct TasksScreen {
	state: Entity<AppState>,
	focus: FocusHandle,
	/// The tasks shown, their order, the one in focus and how.
	side: SideBySide,
	panes: HashMap<TaskId, Entity<TaskPane>>,
	_subscription: Subscription,
}

/// The height of a pane that only holds a question, when others share its column.
const QUESTION: f32 = 268.;
/// The least a pane that shares a column measures before the column scrolls.
const SHORTEST: f32 = 220.;
/// How many tasks the menu and the empty screen offer.
const OFFERED: usize = 8;

impl TasksScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		state.read(cx).send(Command::Board(BoardCommand::Watch));
		let subscription =
			cx.subscribe_in(
				&state,
				window,
				|this, state, event, window, cx| match event {
					Changed::World | Changed::Board => this.load(window, cx),
					Changed::Settings => cx.notify(),
					// A question gains its options, which changes the height of its pane.
					Changed::Conversation(task) if this.panes.contains_key(task) => cx.notify(),
					Changed::Screen if state.read(cx).screen == Screen::Tasks => {
						this.focus.focus(window, cx);
					}
					_ => {}
				},
			);
		let mut this = Self {
			state,
			focus: cx.focus_handle(),
			side: SideBySide::default(),
			panes: HashMap::new(),
			_subscription: subscription,
		};
		this.focus.focus(window, cx);
		this.load(window, cx);
		this
	}

	fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let mut side = state.board.side.clone();
		side.tasks.retain(|task| state.world.task(*task).is_some());
		self.panes.retain(|task, _| side.tasks.contains(task));
		for &task in &side.tasks {
			if self.panes.contains_key(&task) {
				continue;
			}
			self.state.read(cx).send(Command::OpenTask(task));
			let state = self.state.clone();
			let pane = cx.new(|cx| TaskPane::new(task, state, window, cx));
			self.panes.insert(task, pane);
		}
		self.side = side;
		let alone = self.side.one_at_a_time;
		let focused = self.side.in_focus();
		let several = self.side.tasks.len() > 1;
		for (&task, pane) in &self.panes {
			pane.update(cx, |pane, cx| {
				pane.set_place(focused == Some(task), alone && several, cx);
			});
		}
		cx.notify();
	}

	/// Shows another choice of tasks at once, and has the engine keep it.
	fn keep(&mut self, change: impl FnOnce(&mut SideBySide), cx: &mut Context<Self>) {
		let mut side = self.side.clone();
		change(&mut side);
		if side != self.side {
			self.state
				.read(cx)
				.send(Command::Board(BoardCommand::SetSide(side)));
		}
	}

	/// The place of the task in focus and that of the one `step` places from it, going round.
	fn beside(&self, step: isize) -> Option<(usize, usize)> {
		let focused = self.side.in_focus()?;
		let at = self.side.tasks.iter().position(|task| *task == focused)?;
		let next = (at as isize + step).rem_euclid(self.side.tasks.len() as isize);
		Some((at, next as usize))
	}

	fn focus_other(&mut self, step: isize, cx: &mut Context<Self>) {
		let Some((_, next)) = self.beside(step) else {
			return;
		};
		self.keep(|side| side.focused = Some(side.tasks[next]), cx);
	}

	fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		let key = event.keystroke.key.as_str();
		if key == "tab" {
			if event.keystroke.modifiers.shift {
				window.focus_prev(cx);
			} else {
				window.focus_next(cx);
			}
			cx.stop_propagation();
			return;
		}
		// With the keyboard on a button, its keys are its own.
		if !self.focus.is_focused(window) {
			return;
		}
		let modifiers = event.keystroke.modifiers;
		let Some(focused) = self.side.in_focus() else {
			return;
		};
		let chat = self.panes.get(&focused).map(|pane| pane.read(cx).chat());
		match key {
			"left" | "right" => {
				let step = if key == "left" { -1 } else { 1 };
				if modifiers.shift {
					if let Some((at, next)) = self.beside(step) {
						self.keep(|side| side.tasks.swap(at, next), cx);
					}
				} else {
					self.focus_other(step, cx);
				}
			}
			"up" | "down" => {
				let up = key == "up";
				if let Some(chat) = chat {
					chat.update(cx, |chat, cx| {
						chat.choose(
							|at| {
								if up { at.saturating_sub(1) } else { at + 1 }
							},
							cx,
						);
					});
				}
			}
			"enter" if modifiers.secondary(cx) => {
				self.state
					.update(cx, |state, cx| state.open(Screen::Task(focused), cx));
			}
			"enter" => {
				if let Some(chat) = chat {
					chat.update(cx, |chat, cx| chat.confirm(cx));
				}
			}
			_ => {
				let number = key.parse::<usize>().ok().filter(|number| *number > 0);
				let (Some(number), Some(chat)) = (number, chat) else {
					return;
				};
				chat.update(cx, |chat, cx| chat.choose(|_| number - 1, cx));
			}
		}
		cx.stop_propagation();
	}

	/// Tasks that are not shown yet, those that moved last first.
	fn others(&self, cx: &Context<Self>) -> Vec<std::sync::Arc<Task>> {
		let world = &self.state.read(cx).world;
		let mut others: Vec<_> = world
			.tasks()
			.filter(|task| task.state != TaskState::Done && !self.side.tasks.contains(&task.id))
			.cloned()
			.collect();
		others.sort_by_key(|task| std::cmp::Reverse(task.changed_at));
		others.truncate(OFFERED);
		others
	}

	fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let tab = |id: &'static str, name: &'static str, alone: bool| {
			let on = self.side.one_at_a_time == alone;
			div()
				.id(id)
				.role(Role::Tab)
				.aria_label(name)
				.aria_selected(on)
				.tab_index(0)
				.flex_none()
				.flex()
				.items_center()
				.h(px(26.))
				.px(px(8.))
				.rounded(px(6.))
				.whitespace_nowrap()
				.text_color(if on { theme.text_1 } else { theme.text_2 })
				.when(on, |tab| tab.bg(theme.fill_3))
				.when(!on, |tab| tab.hover(|style| style.text_color(theme.text_1)))
				.child(name)
				.on_click(cx.listener(move |this, _, _, cx| {
					this.keep(|side| side.one_at_a_time = alone, cx);
				}))
		};
		let dots = div()
			.flex()
			.items_center()
			.justify_center()
			.size(px(28.))
			.rounded(px(7.))
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1))
			.child(icon(IconName::More).color(theme.text_2));
		let others = self.others(cx).into_iter().map(|task| {
			let this = cx.weak_entity();
			let id = task.id;
			menu_item(task.title.clone(), move |_, cx| {
				this.update(cx, |this, cx| {
					let command = BoardCommand::ShowBeside(id);
					this.state.read(cx).send(Command::Board(command));
				})
				.ok();
			})
			.start(agent_mark(look::mark(task.agent), 14., false, cx))
		});
		let others: Vec<_> = others.collect();
		let this = cx.weak_entity();
		let empty = menu_item(words::take_all_out(cx), move |_, cx| {
			this.update(cx, |this, cx| this.keep(|side| side.tasks.clear(), cx))
				.ok();
		});
		let more = menu("side-more", words::more(cx), dots)
			.by_keyboard()
			.items(others)
			.items((!self.side.tasks.is_empty()).then_some(empty))
			.place(HintSide::Below, HintAlign::Right)
			.width(240.);
		top_bar(&self.state)
			.child(
				div()
					.flex_none()
					.mr(px(6.))
					.weight(600.)
					.child(words::open_tasks(self.side.tasks.len(), cx)),
			)
			.child(tab("side-by-side", words::side_by_side(cx), false))
			.child(tab("one-at-a-time", words::one_at_a_time(cx), true))
			.action(more)
	}

	/// The pane of a task in a box that takes a press to bring the focus to it.
	fn held(&self, task: TaskId, cx: &mut Context<Self>) -> Div {
		let view = self.panes.get(&task).map(|pane| {
			gpui::AnyView::from(pane.clone()).cached(StyleRefinement::default().size_full())
		});
		div()
			.min_w_0()
			.min_h_0()
			.on_any_mouse_down(cx.listener(move |this, _, window, cx| {
				// What is written in the pane keeps the keyboard.
				let writes = this.panes.get(&task).is_some_and(|pane| {
					let chat = pane.read(cx).chat();
					chat.focus_handle(cx).is_focused(window)
				});
				if !writes {
					this.focus.focus(window, cx);
				}
				this.keep(|side| side.focused = Some(task), cx);
			}))
			.on_drop(cx.listener(move |this, dragged: &DraggedPane, _, cx| {
				let from = dragged.task;
				this.keep(
					|side| {
						let place = |id| side.tasks.iter().position(|known| *known == id);
						if let (Some(from), Some(to)) = (place(from), place(task)) {
							let moved = side.tasks.remove(from);
							side.tasks.insert(to, moved);
						}
					},
					cx,
				);
			}))
			.children(view)
	}

	/// Whether the pane of a task only asks something, which needs no more than its height.
	fn only_asks(&self, task: TaskId, cx: &Context<Self>) -> bool {
		self.state
			.read(cx)
			.conversation(task)
			.open_question()
			.is_some_and(|question| !question.details.is_empty())
	}

	fn layout(&self, cx: &mut Context<Self>) -> Div {
		let Some(focused) = self.side.in_focus() else {
			return panes().child(frame(false, cx).flex_1().child(self.nothing(cx)));
		};
		if self.side.one_at_a_time {
			return panes().child(self.held(focused, cx).flex_1());
		}
		let (first, rest) = (self.side.tasks[0], &self.side.tasks[1..]);
		let left = self.held(first, cx).flex_basis(px(0.)).flex_grow(1.06);
		let right = (!rest.is_empty()).then(|| {
			div()
				.id("more-tasks")
				.flex_1()
				.flex_basis(px(0.))
				.min_w_0()
				.min_h_0()
				.flex()
				.flex_col()
				.gap(px(6.))
				.overflow_y_scroll()
				.children(rest.iter().map(|&task| {
					let held = self.held(task, cx);
					if rest.len() > 1 && self.only_asks(task, cx) {
						held.flex_none().h(px(QUESTION))
					} else {
						held.flex_1().flex_basis(px(0.)).min_h(px(SHORTEST))
					}
				}))
		});
		panes().child(left).children(right)
	}

	/// What there is with no task beside another: the ones to choose from.
	fn nothing(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let choices = self.others(cx).into_iter().map(|task| {
			let id = task.id;
			div()
				.id(("pick", id.0 as u64))
				.role(Role::Button)
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(8.))
				.h(px(32.))
				.px(px(10.))
				.rounded(px(7.))
				.hover(|style| style.bg(theme.fill_1))
				.child(agent_mark(look::mark(task.agent), 15., false, cx))
				.child(div().min_w_0().truncate().child(task.title.clone()))
				.on_click(cx.listener(move |this, _, _, cx| {
					let command = BoardCommand::ShowBeside(id);
					this.state.read(cx).send(Command::Board(command));
				}))
		});
		let choices: Vec<_> = choices.collect();
		div()
			.size_full()
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.px(px(32.))
			.child(
				div()
					.mb(px(12.))
					.text_color(theme.text_2)
					.text_center()
					.child(words::pick_tasks(cx)),
			)
			.child(div().w_full().max_w(px(360.)).children(choices))
	}
}

impl Render for TasksScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.size_full()
			.flex()
			.flex_col()
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.child(self.bar(cx))
			.child(self.layout(cx))
	}
}
