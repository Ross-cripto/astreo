//! Every task of every project, in columns by whose turn it is, or as one list.

mod card;
mod items;

use std::sync::Arc;

use astreo_engine::{BoardCommand, Command, Need, ProjectId, Task, TaskId, TaskState};
use astreo_ui::{ActiveTheme, IconName, TextExt, icon, pane};
use gpui::{
	AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, KeyDownEvent, ListAlignment,
	ListState, Render, Role, ScrollHandle, SharedString, Stateful, Subscription, Window, div, list,
	prelude::*, px,
};

use self::items::{Column, Heading, Item, Key};
use crate::{
	AppState, Changed, Screen,
	chrome::{panes, top_bar},
	look,
	text::board as words,
};

pub struct BoardScreen {
	state: Entity<AppState>,
	focus: FocusHandle,
	as_list: bool,
	/// Only the tasks of this project.
	project: Option<ProjectId>,
	all_closed: bool,
	/// Someone with no open task asked to see the closed ones.
	show_empty: bool,
	columns: [Column; 4],
	rows: Column,
	selected: Option<Key>,
	across: ScrollHandle,
	_subscription: Subscription,
}

/// The least a column measures before the board scrolls sideways.
const NARROWEST: f32 = 200.;
/// How wide the face of the bot is when there is nothing to do. It fills 7 of 8 parts of its box.
const FACE: f32 = 136.;

impl BoardScreen {
	pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		state.read(cx).send(Command::Board(BoardCommand::Watch));
		let subscription =
			cx.subscribe_in(
				&state,
				window,
				|this, state, event, window, cx| match event {
					Changed::World | Changed::Board | Changed::Desk(_) | Changed::Settings => {
						this.load(cx);
					}
					Changed::Time => cx.notify(),
					Changed::Screen if state.read(cx).screen == Screen::Board => {
						this.focus.focus(window, cx);
					}
					_ => {}
				},
			);
		let column = || Column {
			items: Vec::new(),
			list: ListState::new(0, ListAlignment::Top, px(300.)),
		};
		let mut this = Self {
			state,
			focus: cx.focus_handle(),
			as_list: false,
			project: None,
			all_closed: false,
			show_empty: false,
			columns: [column(), column(), column(), column()],
			rows: column(),
			selected: None,
			across: ScrollHandle::new(),
			_subscription: subscription,
		};
		this.focus.focus(window, cx);
		this.load(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		// A project that is gone can't be the only one shown.
		self.project = self
			.project
			.filter(|project| state.world.project(*project).is_some());
		let built = items::build(state, self.project, self.all_closed);
		for (column, items) in self.columns.iter_mut().zip(built.columns) {
			column.set(items);
		}
		self.rows.set(built.rows);
		if self.selected.is_none_or(|key| self.place(key).is_none()) {
			self.selected = self.shown().iter().find_map(|column| column.keys().next());
		}
		cx.notify();
	}

	/// The columns on screen: one when it is a list.
	fn shown(&self) -> &[Column] {
		if self.as_list {
			std::slice::from_ref(&self.rows)
		} else {
			&self.columns
		}
	}

	/// The column of something and its place among what can be chosen there.
	fn place(&self, key: Key) -> Option<(usize, usize)> {
		self.shown().iter().enumerate().find_map(|(at, column)| {
			let row = column.keys().position(|known| known == key)?;
			Some((at, row))
		})
	}

	fn select(&mut self, column: usize, row: usize, cx: &mut Context<Self>) {
		let Some(found) = self.shown().get(column) else {
			return;
		};
		let Some(key) = found.keys().nth(row) else {
			return;
		};
		if let Some(index) = found.items.iter().position(|item| item.key() == Some(key)) {
			found.list.scroll_to_reveal_item(index);
		}
		if !self.as_list {
			self.across.scroll_to_item(column);
		}
		self.selected = Some(key);
		cx.notify();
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
		let Some((column, row)) = self.selected.and_then(|key| self.place(key)) else {
			return;
		};
		let count = |at: usize| {
			self.shown()
				.get(at)
				.map_or(0, |column| column.keys().count())
		};
		match key {
			"up" => self.select(column, row.saturating_sub(1), cx),
			"down" => self.select(column, (row + 1).min(count(column).saturating_sub(1)), cx),
			"home" => self.select(column, 0, cx),
			"end" => self.select(column, count(column).saturating_sub(1), cx),
			"left" | "right" => {
				let columns = self.shown().len();
				let next = if key == "left" {
					(0..column).rev().find(|&at| count(at) > 0)
				} else {
					(column + 1..columns).find(|&at| count(at) > 0)
				};
				if let Some(next) = next {
					self.select(next, row.min(count(next) - 1), cx);
				}
			}
			"enter" => {
				if let Some(Key::Task(task)) = self.selected {
					// The card of one to review says that Enter opens its pull request.
					let beside = event.keystroke.modifiers.secondary(cx);
					let state = self.state.read(cx);
					let reviews = state.world.task(task).is_some_and(|task| {
						matches!(task.state, TaskState::Waiting(Need::Review { .. }))
					}) && state
						.board
						.cards
						.get(&task)
						.is_some_and(|card| card.can_open);
					if reviews && !beside {
						self.open_to_send(task, cx);
					} else {
						self.open(task, beside, cx);
					}
				}
			}
			_ => return,
		}
		cx.stop_propagation();
	}

	/// Opens a task with its pull request ready to send, without sending it: the person sees what
	/// goes first.
	fn open_to_send(&mut self, task: TaskId, cx: &mut Context<Self>) {
		self.state.update(cx, |state, _| state.to_send = Some(task));
		self.open(task, false, cx);
	}

	/// Opens a task, alone or `beside` the others, bringing it back if it was closed.
	fn open(&mut self, task: TaskId, beside: bool, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		if state.world.task(task).is_none() {
			// It is on screen again when the engine tells the world with it.
			state.send(Command::Board(BoardCommand::Reopen(task)));
			return;
		}
		self.selected = Some(Key::Task(task));
		if beside {
			state.send(Command::Board(BoardCommand::ShowBeside(task)));
		}
		let screen = if beside {
			Screen::Tasks
		} else {
			Screen::Task(task)
		};
		self.state.update(cx, |state, cx| state.open(screen, cx));
	}

	fn clicked(&mut self, key: Key, event: &ClickEvent, cx: &mut Context<Self>) {
		self.selected = Some(key);
		if let Key::Task(task) = key {
			self.open(task, event.modifiers().secondary(cx), cx);
		}
		cx.notify();
	}

	/// Whether there is nothing to show in columns or rows.
	fn is_empty(&self, cx: &App) -> bool {
		let state = self.state.read(cx);
		state.world.tasks().next().is_none() && state.board.bot_tasks.is_empty() && !self.show_empty
	}

	fn bar(&self, empty: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let title = div().flex_none().weight(600.).child(words::all_tasks(cx));
		if empty {
			return top_bar(&self.state).child(title.ml(px(6.)));
		}
		let tab = |id: SharedString, name: SharedString, on: bool| {
			div()
				.id(id)
				.role(Role::Tab)
				.aria_label(name)
				.aria_selected(on)
				.tab_index(0)
				.flex_none()
				.flex()
				.items_center()
				.gap(px(6.))
				.h(px(26.))
				.rounded(px(6.))
				.whitespace_nowrap()
				.text_color(if on { theme.text_1 } else { theme.text_2 })
				.when(on, |tab| tab.bg(theme.fill_3))
				.when(!on, |tab| tab.hover(|style| style.text_color(theme.text_1)))
		};
		let state = self.state.read(cx);
		// A project whose tasks all wait on others has nothing on the board.
		let with_tasks = state.world.projects.iter().filter(|project| {
			let on_board = |task: &Arc<Task>| task.state != TaskState::Sent;
			self.project == Some(project.id) || project.tasks.iter().any(on_board)
		});
		let projects = std::iter::once((None, SharedString::from(words::all_projects(cx))))
			.chain(with_tasks.map(|project| (Some(project.id), project.name.clone().into())));
		let tabs = div()
			.id("projects")
			.flex()
			.gap(px(8.))
			.min_w_0()
			.overflow_x_scroll()
			.children(projects.map(|(id, name)| {
				let key = id.map_or("all-projects".into(), |id| format!("project-{}", id.0));
				tab(key.into(), name.clone(), self.project == id)
					.px(px(10.))
					.child(name)
					.on_click(cx.listener(move |this, _, _, cx| {
						this.project = id;
						this.load(cx);
					}))
			}));
		let view = |id: &'static str, glyph, name: &'static str, as_list: bool| {
			tab(id.into(), name.into(), self.as_list == as_list)
				.px(px(8.))
				.child(icon(glyph).size(13.))
				.child(name)
				.on_click(cx.listener(move |this, _, window, cx| {
					this.as_list = as_list;
					this.focus.focus(window, cx);
					this.load(cx);
				}))
		};
		top_bar(&self.state)
			.child(title.mr(px(6.)))
			.child(tabs)
			.action(view("as-board", IconName::Board, words::board(cx), false))
			.action(view("as-list", IconName::Lines, words::list(cx), true))
	}

	fn column(&self, at: usize, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let column = &self.columns[at];
		let name = [
			words::your_turn(cx),
			words::working(cx),
			words::done(cx),
			words::bot_tasks(cx),
		][at];
		div()
			.flex_1()
			.flex_basis(px(0.))
			.min_w(px(NARROWEST))
			.min_h_0()
			.flex()
			.flex_col()
			.gap(px(8.))
			.child(
				div()
					.flex_none()
					.flex()
					.gap(px(8.))
					.mb(px(4.))
					.px(px(2.))
					.pb(px(9.))
					.border_b_1()
					.border_color(theme.line_2)
					.weight(550.)
					.child(name)
					.child(
						div()
							.ml_auto()
							.weight(400.)
							.tabular()
							.small()
							.text_color(theme.text_3)
							.child(column.count().to_string()),
					),
			)
			.child(
				// The ring of the card in hand goes outside it, so the list has room around.
				div().flex_1().min_h_0().mx(px(-2.)).mt(px(-2.)).child(
					list(
						column.list.clone(),
						cx.processor(move |this, index, _, cx| this.item(at, index, cx)),
					)
					.size_full(),
				),
			)
	}

	fn item(&mut self, column: usize, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let Some(item) = self.columns[column].items.get(index).cloned() else {
			return div().into_any_element();
		};
		let on = item.key().is_some() && item.key() == self.selected;
		match item {
			Item::Head(heading) => div()
				.w_full()
				.px(px(4.))
				.pt(px(16.))
				.pb(px(6.))
				.child(self.heading(heading, cx))
				.into_any_element(),
			item => div()
				.w_full()
				.px(px(2.))
				.pt(px(2.))
				.pb(px(6.))
				.child(self.card(&item, on, cx))
				.into_any_element(),
		}
	}

	fn heading(&self, heading: Heading, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let name = match heading {
			Heading::Section(section) => items::name(section, cx),
			Heading::Paused => words::paused(cx),
			Heading::Closed { .. } => words::closed(cx),
		};
		let more = matches!(heading, Heading::Closed { more: true }).then(|| {
			let label = if self.all_closed {
				words::see_less(cx)
			} else {
				words::see_all(cx)
			};
			div()
				.id("all-closed")
				.role(Role::Button)
				.tab_index(0)
				.ml_auto()
				.weight(400.)
				.text_color(theme.text_2)
				.hover(|style| style.text_color(theme.text_1))
				.child(label)
				.on_click(cx.listener(|this, _, _, cx| {
					this.all_closed = !this.all_closed;
					this.load(cx);
				}))
		});
		div()
			.flex()
			.type_size(12., 16.)
			.weight(500.)
			.text_color(theme.text_3)
			.child(name)
			.children(more)
	}

	fn row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let Some(item) = self.rows.items.get(index).cloned() else {
			return div().into_any_element();
		};
		if let Item::Head(heading) = item {
			return div()
				.w_full()
				.px(px(10.))
				.pt(px(14.))
				.pb(px(6.))
				.child(self.heading(heading, cx))
				.into_any_element();
		}
		let on = item.key() == self.selected;
		self.line(&item, on, cx).into_any_element()
	}

	/// What there is instead of the board when no task is open.
	fn nothing(&self, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let closed = state.board.closed.first();
		let last = closed
			.map(|closed| words::closed_last(&items::when_closed(closed.at, state.now, cx), cx));
		let face = state
			.world
			.bots
			.first()
			.map(|bot| look::bot(bot, FACE * 8. / 7., true));
		let big = |id: &'static str, label: &'static str| {
			div()
				.id(id)
				.role(Role::Button)
				.tab_index(0)
				.flex()
				.items_center()
				.h(px(36.))
				.px(px(20.))
				.rounded(px(10.))
				.type_size(15., 20.)
				.weight(500.)
				.child(label)
		};
		let app = self.state.clone();
		let new_task = big("new-task", words::new_task(cx))
			.bg(theme.accent_fill)
			.text_color(gpui::white())
			.hover(|style| style.bg(theme.accent_fill.opacity(0.9)))
			.on_click(move |_, _, cx| app.update(cx, |state, cx| state.open(Screen::Home, cx)));
		let see_closed = closed.is_some().then(|| {
			big("see-closed", words::see_closed(cx))
				.bg(theme.fill_2)
				.hover(|style| style.bg(theme.fill_3))
				.on_click(cx.listener(|this, _, _, cx| {
					this.show_empty = true;
					this.all_closed = true;
					this.load(cx);
				}))
		});
		div()
			.id("nothing")
			.size_full()
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.px(px(32.))
			.pb(px(40.))
			.children(face.map(|face| {
				div()
					.flex()
					.items_center()
					.justify_center()
					.h(px(FACE))
					.mb(px(30.))
					.child(face)
			}))
			.child(
				div()
					.type_size(26., 34.)
					.weight(600.)
					.letter_spacing(-0.02)
					.text_center()
					.child(words::nothing_waits(cx)),
			)
			.children(last.map(|last| {
				div()
					.mt(px(7.))
					.type_size(15., 22.)
					.text_color(theme.text_2)
					.text_center()
					.child(last)
			}))
			.child(
				div()
					.flex()
					.gap(px(8.))
					.mt(px(24.))
					.child(new_task)
					.children(see_closed),
			)
	}
}

impl Render for BoardScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let empty = self.is_empty(cx);
		let body = if empty {
			panes().child(pane(false, cx).flex_1().child(self.nothing(cx)))
		} else if self.as_list {
			panes().child(
				pane(false, cx).flex_1().px(px(6.)).pb(px(6.)).child(
					list(
						self.rows.list.clone(),
						cx.processor(|this, index, _, cx| this.row(index, cx)),
					)
					.size_full(),
				),
			)
		} else {
			let columns: Vec<Div> = (0..4)
				.filter(|&at| at < 3 || !self.columns[3].items.is_empty())
				.map(|at| self.column(at, cx))
				.collect();
			panes().child(
				div()
					.id("columns")
					.flex_1()
					.min_w_0()
					.flex()
					.gap(px(16.))
					.pt(px(10.))
					.pl(px(10.))
					.pr(px(12.))
					.overflow_x_scroll()
					.track_scroll(&self.across)
					.children(columns),
			)
		};
		div()
			.size_full()
			.flex()
			.flex_col()
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::key_down))
			.child(self.bar(empty, cx))
			.child(body)
	}
}
