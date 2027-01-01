//! One of the tasks side by side: its bar and its conversation. It is drawn again only when
//! something of its task changes.

use std::sync::Arc;

use astreo_engine::{BoardCommand, Command, Task, TaskId, TaskState};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, agent_mark, icon_button, pane, tile,
};
use gpui::{
	AnyView, AppContext, Context, Entity, Render, StyleRefinement, Subscription, Window, div,
	prelude::*, px,
};

use crate::{
	AppState, Changed, Screen, look,
	screens::task::chat::Chat,
	text::{board as words, common},
};

/// A pane while it is dragged to another place.
pub struct DraggedPane {
	pub task: TaskId,
	title: String,
}

impl Render for DraggedPane {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		div()
			.sans()
			.px(px(10.))
			.py(px(6.))
			.rounded(px(8.))
			.bg(theme.float)
			.text_color(theme.text_1)
			.child(self.title.clone())
	}
}

pub struct TaskPane {
	task: TaskId,
	state: Entity<AppState>,
	chat: Entity<Chat>,
	focused: bool,
	/// It is shown alone, with the way to the others in its bar.
	paged: bool,
	seen: Option<Arc<Task>>,
	_subscription: Subscription,
}

impl TaskPane {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe(&state, |this, state, event, cx| match event {
			Changed::World => {
				let now = state.read(cx).world.task(this.task).cloned();
				if this.seen != now {
					this.seen = now;
					cx.notify();
				}
			}
			Changed::Settings | Changed::Time => cx.notify(),
			_ => {}
		});
		let chat = cx.new(|cx| Chat::beside(task, state.clone(), window, cx));
		let seen = state.read(cx).world.task(task).cloned();
		Self {
			task,
			state,
			chat,
			focused: false,
			paged: false,
			seen,
			_subscription: subscription,
		}
	}

	pub fn chat(&self) -> Entity<Chat> {
		self.chat.clone()
	}

	pub fn set_place(&mut self, focused: bool, paged: bool, cx: &mut Context<Self>) {
		if (self.focused, self.paged) != (focused, paged) {
			(self.focused, self.paged) = (focused, paged);
			cx.notify();
		}
	}

	/// Focuses the task `step` places from this one.
	fn turn(&self, step: isize, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let mut side = state.board.side.clone();
		let Some(at) = side.tasks.iter().position(|task| *task == self.task) else {
			return;
		};
		let next = (at as isize + step).rem_euclid(side.tasks.len() as isize);
		side.focused = Some(side.tasks[next as usize]);
		state.send(Command::Board(BoardCommand::SetSide(side)));
	}
}

impl Render for TaskPane {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let Some(task) = self.seen.clone() else {
			return pane(self.focused, cx).size_full();
		};
		let project = state.world.project(task.project);
		let waiting = matches!(task.state, TaskState::Waiting(_));
		let when = common::ago(task.changed_at, state.now, cx);
		let mark = agent_mark(look::mark(task.agent), 15., false, cx).into_any_element();
		let small = |id: &'static str, glyph, name: &'static str| {
			icon_button(id, glyph, name)
				.size(24., 13.)
				.hint(HintSide::Below, HintAlign::Right)
		};
		let (id, app) = (self.task, self.state.clone());
		let open = small("open-alone", IconName::Popout, words::open_alone(cx)).on_click(
			move |_, _, cx| {
				app.update(cx, |state, cx| state.open(Screen::Task(id), cx));
			},
		);
		let app = self.state.clone();
		let take_out =
			small("take-out", IconName::Close, words::take_out(cx)).on_click(move |_, _, cx| {
				let state = app.read(cx);
				let mut side = state.board.side.clone();
				side.tasks.retain(|task| *task != id);
				state.send(Command::Board(BoardCommand::SetSide(side)));
			});
		let pages = self.paged.then(|| {
			let previous = small("previous", IconName::ChevronLeft, words::previous_task(cx))
				.on_click(cx.listener(|this, _, _, cx| this.turn(-1, cx)));
			let next = small("next", IconName::ChevronRight, words::next_task(cx))
				.on_click(cx.listener(|this, _, _, cx| this.turn(1, cx)));
			div().flex().gap(px(2.)).child(previous).child(next)
		});
		let title = task.title.clone();
		let head = div()
			.id("head")
			.flex_none()
			.flex()
			.items_center()
			.gap(px(8.))
			.h(px(37.))
			.pl(px(14.))
			.pr(px(6.))
			.border_b_1()
			.border_color(theme.line_1)
			.on_drag(
				DraggedPane {
					task: id,
					title: title.clone(),
				},
				|dragged, _, _, cx| {
					let (task, title) = (dragged.task, dragged.title.clone());
					cx.new(|_| DraggedPane { task, title })
				},
			)
			.children(project.map(|project| {
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(7.))
					.text_color(theme.text_3)
					.child(tile(look::tile(project.look), 18.))
					.child(project.name.clone())
			}))
			.child(mark)
			.child(div().min_w_0().truncate().weight(600.).child(title))
			.child(
				div()
					.ml_auto()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(2.))
					.child(
						div()
							.mr(px(4.))
							.text_size(px(12.))
							.text_color(if waiting {
								theme.warn_ink
							} else {
								theme.text_3
							})
							.child(when),
					)
					.children(pages)
					.child(open)
					.child(take_out),
			);
		let chat = AnyView::from(self.chat.clone()).cached(StyleRefinement::default().size_full());
		pane(self.focused, cx)
			.size_full()
			.child(head)
			.child(div().flex_1().min_h_0().child(chat))
	}
}
