//! A task: the conversation with its agent and, beside it, a panel with what came of it.

mod audit;
mod changes;
pub(crate) mod chat;
mod empty;
mod files;
mod halt;
pub(crate) mod left;
mod live;
mod model;
mod offer;
pub(crate) mod panel;
mod plan;
mod preview;
mod pull_request;
mod remembered;
mod result;
mod terminal;
#[cfg(all(test, feature = "sample"))]
mod tests;
mod write;

use astreo_engine::{Command, TaskId};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, Menu, TextExt, agent_mark,
	field_area, icon, icon_button, menu, menu_item, tile,
};
use chat::{Chat, ChatEvent};
use gpui::{
	App, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable, Render, StyleRefinement,
	Subscription, Window, div, prelude::*, px,
};
use panel::{Panel, PanelEvent};

use crate::{
	AppState, Changed,
	actions::{
		ShowAudit, ShowChanges, ShowFiles, ShowPreview, ShowTerminal, StopAgent, TASK, TogglePanel,
	},
	chrome::{panes, top_bar},
	look,
	text::task as text,
};

pub use halt::is_at_work;
pub use panel::PanelView;
#[cfg(feature = "sample")]
pub use preview::Preview;
pub use terminal::{TerminalsEvent, TerminalsView};

pub struct TaskScreen {
	task: TaskId,
	state: Entity<AppState>,
	chat: Entity<Chat>,
	panel: Entity<Panel>,
	panel_open: bool,
	/// While its name is being changed.
	renaming: Option<Renaming>,
	_subscriptions: [Subscription; 3],
}

struct Renaming {
	field: Entity<Field>,
	_subscription: Subscription,
}

impl Focusable for TaskScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.chat.focus_handle(cx)
	}
}

impl TaskScreen {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let chat = cx.new(|cx| Chat::new(task, state.clone(), window, cx));
		let panel = cx.new(|cx| Panel::new(task, state.clone(), window, cx));
		let subscriptions = [
			cx.subscribe(&state, move |this, _, event, cx| match event {
				Changed::World | Changed::Layout => cx.notify(),
				Changed::Conversation(id) | Changed::Changes(id) if *id == task => {
					this.place_question(cx);
				}
				_ => {}
			}),
			cx.subscribe_in(&panel, window, |this, _, event, window, cx| match event {
				PanelEvent::Moved => {
					this.keep_panel(cx);
					this.place_question(cx);
					cx.notify();
				}
				PanelEvent::Left => this.chat.focus_handle(cx).focus(window, cx),
			}),
			cx.subscribe_in(&chat, window, |this, _, event, window, cx| {
				this.set_panel_open(true, cx);
				match event {
					ChatEvent::ReadChanges(path) => this.panel.update(cx, |panel, cx| {
						panel.read(path.as_deref(), cx);
					}),
					ChatEvent::ReadAudit => this.show(PanelView::Audit, window, cx),
					ChatEvent::OpenLine(path, number) => this.panel.update(cx, |panel, cx| {
						panel.open_line(path, *number, window, cx);
					}),
					ChatEvent::OpenFile(path) => this.panel.update(cx, |panel, cx| {
						panel.open_file(path, window, cx);
					}),
				}
			}),
		];
		let left = left::of(task, cx);
		if left != left::Left::default() {
			panel.update(cx, |panel, cx| {
				panel.bring_back(left.view, left.below, window, cx);
			});
		}
		let mut this = Self {
			task,
			state,
			chat,
			panel,
			panel_open: left.open,
			renaming: None,
			_subscriptions: subscriptions,
		};
		this.place_question(cx);
		this
	}

	pub fn panel(&self) -> &Entity<Panel> {
		&self.panel
	}

	pub fn set_panel_open(&mut self, open: bool, cx: &mut Context<Self>) {
		self.panel_open = open;
		self.keep_panel(cx);
		self.place_question(cx);
		cx.notify();
	}

	fn keep_panel(&self, cx: &mut Context<Self>) {
		let (view, below) = self.panel.read(cx).left();
		let left = left::Left {
			open: self.panel_open,
			view,
			below,
		};
		left::keep(self.task, left, cx);
	}

	fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.set_panel_open(!self.panel_open, cx);
		if !self.panel_open {
			// It may have been in the panel.
			self.chat.focus_handle(cx).focus(window, cx);
		}
	}

	/// Puts a view of the panel in sight, which opens if it has to. In the terminal the person can
	/// write at once; the same again, from there, opens another one.
	pub fn show(&mut self, view: PanelView, window: &mut Window, cx: &mut Context<Self>) {
		let had_terminal = self.panel_open && self.panel.read(cx).has_terminal(window, cx);
		let was_expanded = self.panel_open && self.panel.read(cx).is_expanded(cx);
		self.set_panel_open(true, cx);
		if had_terminal && view == PanelView::Terminal {
			return self.panel.update(cx, |panel, cx| panel.open_terminal(cx));
		}
		self.panel
			.update(cx, |panel, cx| panel.show(view, window, cx));
		// These two don't take it, and the changes that had it are gone.
		let only_read = matches!(view, PanelView::Audit | PanelView::Preview);
		if had_terminal && view != PanelView::Terminal || was_expanded && only_read {
			self.chat.focus_handle(cx).focus(window, cx);
		}
	}

	/// Puts in sight the terminal that another part has just asked the engine for, and the keyboard
	/// in it as soon as it opens.
	pub fn await_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.set_panel_open(true, cx);
		self.panel
			.update(cx, |panel, cx| panel.await_terminal(window, cx));
	}

	/// The question is answered where its line is: in the changes when they show it, in the
	/// conversation when they don't.
	fn place_question(&mut self, cx: &mut Context<Self>) {
		let in_panel = self.panel_open && self.panel.read(cx).shows_question(cx);
		let alone = !self.panel_open;
		self.chat.update(cx, |chat, cx| {
			chat.set_place(alone, in_panel, cx);
		});
	}

	fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let world = &self.state.read(cx).world;
		let Some(name) = world.task(self.task).map(|task| task.title.clone()) else {
			return;
		};
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(text::rename(cx))
				.type_size(13., 16.)
				.text_to_edit(&name)
		});
		field.update(cx, |field, cx| field.select_all(window, cx));
		let subscription =
			cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
				match event {
					FieldEvent::Sent | FieldEvent::Blurred => {
						let text = field.read(cx).text();
						if this.renaming.take().is_some() && text.trim() != name {
							let task = this.task;
							let rename = Command::RenameTask { task, name: text };
							this.state.read(cx).send(rename);
						}
					}
					FieldEvent::Cancelled => this.renaming = None,
					_ => return,
				}
				if !matches!(event, FieldEvent::Blurred) {
					this.chat.focus_handle(cx).focus(window, cx);
				}
				cx.notify();
			});
		field.focus_handle(cx).focus(window, cx);
		self.renaming = Some(Renaming {
			field,
			_subscription: subscription,
		});
		cx.notify();
	}

	/// What can be done with the task, besides working in it.
	fn more(&self, branch: Option<String>, cx: &mut Context<Self>) -> Menu {
		let (this, state, task) = (cx.entity(), self.state.clone(), self.task);
		let review = self.state.read(cx).review(task);
		// The system of this computer can't open what is in another.
		let copy = review
			.copy
			.clone()
			.filter(|_| !self.state.read(cx).is_device());
		let show = if cfg!(target_os = "macos") {
			text::show_in_finder(cx)
		} else {
			text::show_folder(cx)
		};
		let dots = icon_button("more", IconName::More, text::more(cx))
			.hint(HintSide::Below, HintAlign::Right);
		menu("task-menu", text::more(cx), dots)
			.place(HintSide::Below, HintAlign::Right)
			.item(menu_item(text::rename(cx), move |window, cx| {
				this.update(cx, |this, cx| this.rename(window, cx));
			}))
			.items(branch.map(|branch| {
				menu_item(text::copy_branch(cx), move |_, cx| {
					cx.write_to_clipboard(ClipboardItem::new_string(branch.clone()));
				})
			}))
			.items(copy.map(|copy| menu_item(show, move |_, cx| cx.reveal_path(&copy))))
			.item(
				menu_item(text::close(cx), move |_, cx| {
					state.update(cx, |state, cx| state.close_task(task, cx));
				})
				.apart(),
			)
	}

	fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let world = self.state.read(cx).world.clone();
		let task = world.task(self.task)?;
		let project = world.project(task.project)?;
		let (name, glyph) = if self.panel_open {
			(text::hide_panel(cx), IconName::PanelOpen)
		} else {
			(text::show_panel(cx), IconName::Panel)
		};
		let open = self.panel_open;
		let bar = top_bar(&self.state)
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.gap(px(7.))
					.text_color(theme.text_2)
					.child(tile(look::tile(project.look), 18.))
					.child(project.name.clone()),
			)
			.child(div().text_color(theme.text_3).child("/"))
			.child(agent_mark(look::mark(task.agent), 15., false, cx))
			.child(match &self.renaming {
				Some(renaming) => field_area(&renaming.field, cx)
					.w(px(260.))
					.min_w_0()
					.px(px(6.))
					.py(px(4.))
					.rounded(px(6.))
					.bg(theme.fill_2)
					.child(renaming.field.clone()),
				None => div()
					.min_w_0()
					.truncate()
					.weight(600.)
					.child(task.title.clone()),
			})
			.children(
				task.branch
					.clone()
					.map(|branch| branch_name(branch, cx).ml(px(6.))),
			);
		if open && self.panel.read(cx).is_expanded(cx) {
			let smaller = icon_button("smaller", IconName::Collapse, text::smaller(cx))
				.size(28., 15.)
				.key("esc")
				.hint(HintSide::Below, HintAlign::Right)
				.on_click(cx.listener(|this, _, _, cx| {
					this.panel.update(cx, |panel, cx| panel.make_smaller(cx));
				}));
			return Some(bar.action(smaller));
		}
		Some(
			bar.action(
				icon_button("toggle-panel", glyph, name)
					.size(28., 15.)
					.over(theme.fill_2)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.toggle_panel(window, cx))),
			)
			.action(self.more(task.branch.clone(), cx)),
		)
	}
}

impl Render for TaskScreen {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let fill = StyleRefinement::default().size_full();
		let expanded = self.panel_open && self.panel.read(cx).is_expanded(cx);
		let alone = !self.state.read(cx).sidebar_open;
		let side = |grow: f32| {
			let mut side = div().min_w_0().h_full().flex_basis(px(0.)).flex_shrink_1();
			side.style().flex_grow = Some(grow);
			side
		};
		div()
			.size_full()
			.flex()
			.flex_col()
			.key_context(TASK)
			.on_action(cx.listener(|this, _: &StopAgent, _, cx| {
				this.state.read(cx).send(Command::Stop(this.task));
			}))
			.on_action(cx.listener(|this, _: &TogglePanel, window, cx| {
				this.toggle_panel(window, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowChanges, window, cx| {
				this.show(PanelView::Changes, window, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowAudit, window, cx| {
				this.show(PanelView::Audit, window, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowFiles, window, cx| {
				this.show(PanelView::Files, window, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowPreview, window, cx| {
				this.show(PanelView::Preview, window, cx);
			}))
			.on_action(cx.listener(|this, _: &ShowTerminal, window, cx| {
				this.show(PanelView::Terminal, window, cx);
			}))
			.children(self.bar(cx))
			.child(
				panes()
					.when(alone, |row| row.pl(px(6.)))
					.when(!expanded, |row| {
						row.child(side(1.).child(self.chat.clone().cached(fill.clone())))
					})
					.when(self.panel_open, |row| {
						row.child(side(1.14).child(self.panel.clone().cached(fill)))
					}),
			)
	}
}

pub(crate) fn branch_name(name: String, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(5.))
		.text_color(theme.text_2)
		.whitespace_nowrap()
		.child(icon(IconName::Branch).size(13.).color(theme.text_3))
		.child(div().min_w_0().truncate().child(name))
}
