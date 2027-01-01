//! The panel beside a conversation and the bar that chooses what it shows.

use astreo_engine::TaskId;
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, dot, hint, icon_button, pane, progress_dashes,
};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, Focusable, Render, Subscription, Window, div,
	prelude::*, px,
};

use super::{
	audit::{AuditEvent, AuditView},
	changes::{ChangesEvent, ChangesView},
	files::TaskFiles,
};
use crate::{AppState, Changed, text::task as text};

/// What the panel can show. Each has its own file beside this one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelView {
	#[default]
	Changes,
	Audit,
	Files,
	Preview,
	Terminal,
}

impl PanelView {
	const ALL: [Self; 5] = [
		Self::Changes,
		Self::Audit,
		Self::Files,
		Self::Preview,
		Self::Terminal,
	];

	fn name(self, cx: &App) -> &'static str {
		match self {
			Self::Changes => text::changes(cx),
			Self::Audit => text::audit(cx),
			Self::Files => text::project_files(cx),
			Self::Preview => text::preview(cx),
			Self::Terminal => text::terminal(cx),
		}
	}

	fn icon(self) -> IconName {
		match self {
			Self::Changes => IconName::Branch,
			Self::Audit => IconName::Audit,
			Self::Files => IconName::Folder,
			Self::Preview => IconName::Globe,
			Self::Terminal => IconName::Terminal,
		}
	}
}

pub enum PanelEvent {
	/// It shows something else, or takes another size.
	Moved,
}

pub struct Panel {
	task: TaskId,
	state: Entity<AppState>,
	view: PanelView,
	changes: Entity<ChangesView>,
	audit: Entity<AuditView>,
	/// Made when the person first looks at them.
	files: Option<Entity<TaskFiles>>,
	_subscriptions: [Subscription; 3],
}

impl EventEmitter<PanelEvent> for Panel {}

impl Panel {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let audit = cx.new(|cx| AuditView::new(task, state.clone(), cx));
		let changes = cx.new(|cx| ChangesView::new(task, state.clone(), cx));
		let subscriptions = [
			cx.subscribe(&state, move |_, _, event, cx| match event {
				Changed::Conversation(id) | Changed::Changes(id) | Changed::Review(id)
					if *id == task =>
				{
					cx.notify();
				}
				_ => {}
			}),
			cx.subscribe(&audit, |this: &mut Self, _, event, cx| {
				let AuditEvent::Read(path) = event;
				this.read(path.as_deref(), cx);
			}),
			cx.subscribe(&changes, |this: &mut Self, _, event, cx| match event {
				ChangesEvent::Smaller => this.set_expanded(false, cx),
			}),
		];
		Self {
			changes,
			audit,
			files: None,
			task,
			state,
			view: PanelView::default(),
			_subscriptions: subscriptions,
		}
	}

	pub fn show(&mut self, view: PanelView, cx: &mut Context<Self>) {
		self.view = view;
		if let Some(files) = &self.files {
			files.update(cx, |files, cx| {
				files.set_in_sight(view == PanelView::Files, cx);
			});
		}
		if view != PanelView::Changes {
			self.set_expanded(false, cx);
		}
		cx.emit(PanelEvent::Moved);
		cx.notify();
	}

	/// Gives the changes the whole window, or only the side of the conversation.
	pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
		self.changes
			.update(cx, |changes, cx| changes.set_wide(expanded, cx));
		cx.emit(PanelEvent::Moved);
		cx.notify();
	}

	/// Shows the changes, from a file on if there is one.
	pub fn read(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
		if let Some(path) = path {
			self.changes
				.update(cx, |changes, cx| changes.show(path, cx));
		}
		self.show(PanelView::Changes, cx);
	}

	/// Goes to the files of the task's copy.
	pub fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<TaskFiles> {
		let (task, state) = (self.task, self.state.clone());
		let files = self
			.files
			.get_or_insert_with(|| cx.new(|cx| TaskFiles::new(task, state, window, cx)))
			.clone();
		window.focus(&files.focus_handle(cx), cx);
		self.show(PanelView::Files, cx);
		files
	}

	#[cfg(feature = "sample")]
	pub fn audit(&self) -> &Entity<AuditView> {
		&self.audit
	}

	#[cfg(feature = "sample")]
	pub fn changes(&self) -> &Entity<ChangesView> {
		&self.changes
	}

	pub fn is_expanded(&self, cx: &App) -> bool {
		self.changes.read(cx).is_wide()
	}

	/// Whether the person can read and answer the open question here.
	pub fn shows_question(&self, cx: &App) -> bool {
		self.view == PanelView::Changes && self.changes.read(cx).shows_question()
	}

	fn tab(&self, view: PanelView, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let on = self.view == view;
		let align = if view == PanelView::Changes {
			HintAlign::Left
		} else {
			HintAlign::Center
		};
		let unchecked = || {
			let review = self.state.read(cx).review(self.task);
			review
				.audit
				.as_ref()
				.is_some_and(|audit| !audit.unchecked.is_empty())
		};
		let attention = view == PanelView::Audit && !on && unchecked();
		div()
			.relative()
			.child(
				icon_button(("panel-view", view as usize), view.icon(), view.name(cx))
					.size(26., 15.)
					.width(32.)
					.radius(6.)
					.selected(on)
					.hint(HintSide::Above, align)
					.on_click(cx.listener(move |this, _, window, cx| match view {
						PanelView::Files => _ = this.show_files(window, cx),
						_ => this.show(view, cx),
					})),
			)
			.when(attention, |tab| {
				let dot = dot(cx.theme().warn, 5.);
				tab.child(dot.absolute().top(px(4.)).right(px(4.)))
			})
	}

	/// What the view in sight adds to the bar.
	fn tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		if self.view != PanelView::Changes {
			return None;
		}
		let changes = self.state.read(cx).changes(self.task);
		let (read, total) = (changes.read(), changes.files.len());
		Some(
			div()
				.flex()
				.items_center()
				.gap(px(6.))
				.when(total > 0, |tools| {
					tools.child(
						hint("read-files", text::read_of(read, total, cx))
							.align(HintAlign::Left)
							.child(
								div()
									.flex()
									.items_center()
									.h(px(24.))
									.child(progress_dashes(read, total, 14., cx)),
							),
					)
				})
				.child(
					icon_button("expand", IconName::Expand, text::full_screen(cx))
						.size(26., 13.)
						.radius(6.)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(cx.listener(|this, _, window, cx| {
							this.changes.focus_handle(cx).focus(window, cx);
							this.set_expanded(true, cx);
						})),
				)
				.into_any_element(),
		)
	}
}

impl Render for Panel {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		if self.is_expanded(cx) {
			return pane(true, cx).size_full().child(self.changes.clone());
		}
		let theme = cx.theme();
		let tabs: Vec<_> = PanelView::ALL.map(|view| self.tab(view, cx)).into();
		let bar = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(2.))
			.h(px(37.))
			.px(px(6.))
			.border_b_1()
			.border_color(theme.line_1)
			.children(tabs)
			.child(div().ml_auto().children(self.tools(cx)));
		let view = match self.view {
			PanelView::Changes => Some(self.changes.clone().into_any_element()),
			PanelView::Audit => Some(self.audit.clone().into_any_element()),
			PanelView::Files => self.files.clone().map(|files| files.into_any_element()),
			_ => None,
		};
		pane(false, cx)
			.size_full()
			.child(bar)
			.child(div().flex_1().min_h_0().children(view))
	}
}
