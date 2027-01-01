//! The panel beside a conversation and the bar that chooses what it shows.

use astreo_engine::TaskId;
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, dot, hint, icon_button, pane, progress_dashes,
};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, Focusable, Render, Subscription, Window, div,
	prelude::*, px, relative,
};

use super::{changes::ChangesView, files::TaskFiles, preview::Preview};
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
	expanded: bool,
	changes: Entity<ChangesView>,
	/// Made when the person first looks at them.
	files: Option<Entity<TaskFiles>>,
	preview: Option<Entity<Preview>>,
	/// What is below the preview, when the person looks at two things.
	below: Option<PanelView>,
	/// What was seen before the preview.
	before: PanelView,
	_subscription: Subscription,
}

impl EventEmitter<PanelEvent> for Panel {}

impl Panel {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe(&state, move |_, _, event, cx| match event {
			Changed::Conversation(id) | Changed::Changes(id) | Changed::Web(id) if *id == task => {
				cx.notify();
			}
			_ => {}
		});
		Self {
			changes: cx.new(|cx| ChangesView::new(task, state.clone(), cx)),
			files: None,
			preview: None,
			below: None,
			before: PanelView::default(),
			task,
			state,
			view: PanelView::default(),
			expanded: false,
			_subscription: subscription,
		}
	}

	pub fn show(&mut self, view: PanelView, cx: &mut Context<Self>) {
		if self.below.is_some() && view != PanelView::Preview {
			// The preview stays, and what the person chose goes below.
			self.below = Some(view);
		} else {
			if self.view != PanelView::Preview {
				self.before = self.view;
			}
			self.view = view;
		}
		self.tell_in_sight(cx);
		if view != PanelView::Changes {
			self.expanded = false;
		}
		cx.emit(PanelEvent::Moved);
		cx.notify();
	}

	/// Whether the person sees it, alone or with another.
	fn is_shown(&self, view: PanelView) -> bool {
		self.view == view || self.below == Some(view)
	}

	fn tell_in_sight(&self, cx: &mut Context<Self>) {
		if let Some(files) = &self.files {
			let in_sight = self.is_shown(PanelView::Files);
			files.update(cx, |files, cx| files.set_in_sight(in_sight, cx));
		}
		if let Some(preview) = &self.preview {
			let in_sight = self.is_shown(PanelView::Preview);
			preview.update(cx, |preview, cx| preview.set_in_sight(in_sight, cx));
		}
	}

	/// Goes to the web of the task.
	pub fn show_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Preview> {
		let (task, state) = (self.task, self.state.clone());
		let preview = self
			.preview
			.get_or_insert_with(|| {
				let preview = cx.new(|cx| Preview::new(task, state, window, cx));
				// Its tools are in the bar here.
				cx.observe(&preview, |_, _, cx| cx.notify()).detach();
				preview
			})
			.clone();
		window.focus(&preview.focus_handle(cx), cx);
		self.show(PanelView::Preview, cx);
		preview
	}

	/// Puts what was seen before below the preview, or takes it away.
	fn toggle_below(&mut self, cx: &mut Context<Self>) {
		self.below = match self.below {
			Some(_) => None,
			None => Some(self.before),
		};
		self.tell_in_sight(cx);
		cx.emit(PanelEvent::Moved);
		cx.notify();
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

	pub fn is_expanded(&self) -> bool {
		self.expanded
	}

	/// Whether the person can read and answer the open question here.
	pub fn shows_question(&self, cx: &App) -> bool {
		self.is_shown(PanelView::Changes) && self.changes.read(cx).shows_question()
	}

	fn tab(&self, view: PanelView, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let on = self.is_shown(view);
		let align = if view == PanelView::Changes {
			HintAlign::Left
		} else {
			HintAlign::Center
		};
		let unchecked = || {
			let ready = self.state.read(cx).conversation(self.task).ready;
			ready.is_some_and(|ready| ready.unchecked > 0)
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
						PanelView::Preview => _ = this.show_preview(window, cx),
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
		if self.view == PanelView::Preview {
			return self.preview_tools(cx);
		}
		if self.view != PanelView::Changes {
			return None;
		}
		let changes = self.state.read(cx).changes(self.task);
		let (read, total) = (changes.read(), changes.files.len());
		let (glyph, name) = if self.expanded {
			(IconName::Collapse, text::smaller(cx))
		} else {
			(IconName::Expand, text::full_screen(cx))
		};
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
									.child(progress_dashes(read, total, cx)),
							),
					)
				})
				.child(
					icon_button("expand", glyph, name)
						.size(26., 13.)
						.radius(6.)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.expanded = !this.expanded;
							cx.emit(PanelEvent::Moved);
							cx.notify();
						})),
				)
				.into_any_element(),
		)
	}

	fn preview_tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		let preview = self.preview.as_ref()?;
		let split = self.below.is_some();
		if !preview.read(cx).is_on() && !split {
			return None;
		}
		let outside = preview.update(cx, |preview, cx| preview.tools(cx));
		Some(
			div()
				.flex()
				.items_center()
				.gap(px(6.))
				.child(
					icon_button("two-things", IconName::Rows, text::two_things(cx))
						.size(26., 14.)
						.radius(6.)
						.selected(split)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| this.toggle_below(cx))),
				)
				.children(outside)
				.into_any_element(),
		)
	}

	fn content(&self, view: PanelView) -> Option<AnyElement> {
		match view {
			PanelView::Changes => Some(self.changes.clone().into_any_element()),
			PanelView::Files => self.files.clone().map(|files| files.into_any_element()),
			PanelView::Preview => self
				.preview
				.clone()
				.map(|preview| preview.into_any_element()),
			_ => None,
		}
	}
}

impl Render for Panel {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
		let below = self.below.map(|view| {
			div()
				.h(relative(0.42))
				.flex_none()
				.border_t_1()
				.border_color(theme.line_2)
				.children(self.content(view))
		});
		pane(false, cx)
			.size_full()
			.child(bar)
			.child(div().flex_1().min_h_0().children(self.content(self.view)))
			.children(below)
	}
}
