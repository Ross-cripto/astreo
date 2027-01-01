//! The panel beside a conversation and the bar that chooses what it shows.

use astreo_engine::TaskId;
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, dot, hint, icon_button, pane, progress_dashes,
};
use gpui::{
	AnyElement, App, Context, Entity, EventEmitter, Render, Subscription, Window, div, prelude::*,
	px,
};

use super::{
	audit::{AuditEvent, AuditView},
	changes::ChangesView,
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
	expanded: bool,
	changes: Entity<ChangesView>,
	audit: Entity<AuditView>,
	_subscriptions: [Subscription; 2],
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
		];
		Self {
			changes: cx.new(|cx| ChangesView::new(task, state.clone(), cx)),
			audit,
			task,
			state,
			view: PanelView::default(),
			expanded: false,
			_subscriptions: subscriptions,
		}
	}

	pub fn show(&mut self, view: PanelView, cx: &mut Context<Self>) {
		self.view = view;
		if view != PanelView::Changes {
			self.expanded = false;
		}
		cx.emit(PanelEvent::Moved);
		cx.notify();
	}

	/// Shows the changes, from a file on if there is one.
	pub fn read(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
		if let Some(path) = path {
			self.changes.update(cx, |changes, cx| changes.show(path, cx));
		}
		self.show(PanelView::Changes, cx);
	}

	#[cfg(feature = "sample")]
	pub fn audit(&self) -> &Entity<AuditView> {
		&self.audit
	}

	pub fn is_expanded(&self) -> bool {
		self.expanded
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
			review.audit.as_ref().is_some_and(|audit| !audit.unchecked.is_empty())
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
					.on_click(cx.listener(move |this, _, _, cx| this.show(view, cx))),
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
		let view = match self.view {
			PanelView::Changes => Some(self.changes.clone().into_any_element()),
			PanelView::Audit => Some(self.audit.clone().into_any_element()),
			_ => None,
		};
		pane(false, cx)
			.size_full()
			.child(bar)
			.child(div().flex_1().min_h_0().children(view))
	}
}
