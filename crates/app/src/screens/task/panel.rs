//! The panel beside a conversation and the bar that chooses what it shows: one view or, when the
//! person asks for it, two, one over the other.

use astreo_engine::{TaskId, TaskState};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, dot, hint, icon_button, pane, progress_dashes,
};
use gpui::{
	AnyElement, App, Context, CursorStyle, DragMoveEvent, Empty, Entity, EventEmitter, Focusable,
	KeyDownEvent, MouseButton, Pixels, Render, Role, StyleRefinement, Subscription, Window, div,
	prelude::*, px,
};

use super::{
	changes::ChangesView,
	empty,
	files::TaskFiles,
	preview::Preview,
	terminal::{TerminalsEvent, TerminalsView},
};
use crate::{
	AppState, Changed,
	marks::{self, Mark},
	text::{task as text, terminal as words},
};

/// How tall the view below is when it appears, and the least that each of the two can be.
const BELOW: Pixels = px(193.);
const LEAST: Pixels = px(110.);
/// What each press of an arrow moves the divider: a line of a terminal.
const STEP: Pixels = px(19.);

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

	fn remove(self, cx: &App) -> &'static str {
		match self {
			Self::Changes => words::remove_changes(cx),
			Self::Audit => words::remove_audit(cx),
			Self::Files => words::remove_files(cx),
			Self::Preview => words::remove_preview(cx),
			Self::Terminal => words::remove_terminal(cx),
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
	/// What had the keyboard is gone from it.
	Left,
}

pub struct Panel {
	task: TaskId,
	state: Entity<AppState>,
	view: PanelView,
	/// The second one, under the other.
	below: Option<PanelView>,
	below_height: Pixels,
	/// The last one in sight that was not the terminal, which is what goes over it.
	last: PanelView,
	expanded: bool,
	changes: Entity<ChangesView>,
	/// Made when the person first looks at them.
	files: Option<Entity<TaskFiles>>,
	preview: Option<Entity<Preview>>,
	terminals: Entity<TerminalsView>,
	_subscriptions: [Subscription; 3],
}

impl EventEmitter<PanelEvent> for Panel {}

/// The divider, while it is dragged.
struct Divider;

impl Render for Divider {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		Empty
	}
}

impl Panel {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let changes = cx.new(|cx| ChangesView::new(task, state.clone(), cx));
		let terminals = cx.new(|cx| TerminalsView::new(task, state.clone(), window, cx));
		let subscriptions = [
			cx.subscribe(&state, move |_, _, event, cx| match event {
				Changed::Conversation(id) | Changed::Changes(id) | Changed::Web(id)
					if *id == task =>
				{
					cx.notify();
				}
				// What its agent is doing is said while nothing has changed.
				Changed::World => cx.notify(),
				_ => {}
			}),
			cx.observe(&terminals, |_, _, cx| cx.notify()),
			cx.subscribe(&terminals, |this, _, event, cx| match event {
				TerminalsEvent::Empty => this.without_terminals(cx),
			}),
		];
		Self {
			changes,
			files: None,
			preview: None,
			terminals,
			task,
			state,
			view: PanelView::default(),
			below: None,
			below_height: BELOW,
			last: PanelView::default(),
			expanded: false,
			_subscriptions: subscriptions,
		}
	}

	/// Puts a view in sight, in the place of the one on top, and the keyboard in it if it is one to
	/// write in.
	pub fn show(&mut self, view: PanelView, window: &mut Window, cx: &mut Context<Self>) {
		if view == PanelView::Files {
			let (task, state) = (self.task, self.state.clone());
			let files = self
				.files
				.get_or_insert_with(|| cx.new(|cx| TaskFiles::new(task, state, window, cx)));
			window.focus(&files.focus_handle(cx), cx);
		}
		if view == PanelView::Preview {
			let preview = self.preview(window, cx);
			window.focus(&preview.focus_handle(cx), cx);
		}
		self.look_at(view, cx);
		if view == PanelView::Terminal {
			self.terminals
				.update(cx, |terminals, cx| terminals.enter(window, cx));
		}
	}

	/// The same for a view to read, with the keyboard where it was.
	pub fn look_at(&mut self, view: PanelView, cx: &mut Context<Self>) {
		if self.below != Some(view) {
			self.view = view;
		}
		if view != PanelView::Changes {
			self.expanded = false;
		}
		if view != PanelView::Terminal {
			self.last = view;
		}
		self.moved(cx);
	}

	/// The web of the task.
	pub fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Preview> {
		let (task, state) = (self.task, self.state.clone());
		let preview = self.preview.get_or_insert_with(|| {
			let preview = cx.new(|cx| Preview::new(task, state, window, cx));
			// Its tools are in the bar here.
			cx.observe(&preview, |_, _, cx| cx.notify()).detach();
			preview
		});
		preview.clone()
	}

	/// Two views at once.
	pub fn split(
		&mut self,
		above: PanelView,
		below: PanelView,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if above == below {
			return;
		}
		if [above, below].contains(&PanelView::Preview) {
			self.preview(window, cx);
		}
		(self.view, self.below) = (above, Some(below));
		self.expanded = false;
		self.moved(cx);
		if [above, below].contains(&PanelView::Terminal) {
			self.terminals
				.update(cx, |terminals, cx| terminals.enter(window, cx));
		}
	}

	pub fn terminals(&self) -> &Entity<TerminalsView> {
		&self.terminals
	}

	pub fn has_terminal(&self, window: &Window, cx: &App) -> bool {
		self.shows(PanelView::Terminal) && self.terminals.read(cx).has_keyboard(window, cx)
	}

	pub fn open_terminal(&mut self, cx: &mut Context<Self>) {
		self.terminals
			.update(cx, |terminals, cx| terminals.open(cx));
	}

	pub fn await_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.terminals
			.update(cx, |terminals, _| terminals.expect_one());
		self.show(PanelView::Terminal, window, cx);
	}

	fn shows(&self, view: PanelView) -> bool {
		self.view == view || self.below == Some(view)
	}

	fn unsplit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.below = None;
		self.moved(cx);
		if self.view == PanelView::Terminal {
			self.terminals
				.update(cx, |terminals, cx| terminals.enter(window, cx));
		} else {
			cx.emit(PanelEvent::Left);
		}
	}

	/// An empty terminal is no use: what was there before comes back.
	fn without_terminals(&mut self, cx: &mut Context<Self>) {
		if self.below == Some(PanelView::Terminal) {
			self.below = None;
		} else if self.view == PanelView::Terminal {
			self.view = self.below.take().unwrap_or(self.last);
		}
		self.moved(cx);
		cx.emit(PanelEvent::Left);
	}

	fn moved(&mut self, cx: &mut Context<Self>) {
		let in_sight = self.shows(PanelView::Files);
		if let Some(files) = &self.files {
			files.update(cx, |files, cx| files.set_in_sight(in_sight, cx));
		}
		let in_sight = self.shows(PanelView::Preview);
		let is_last = self.below.is_none_or(|view| view == PanelView::Preview);
		if let Some(preview) = &self.preview {
			preview.update(cx, |preview, cx| {
				preview.set_in_sight(in_sight, cx);
				preview.set_last(is_last, cx);
			});
		}
		cx.emit(PanelEvent::Moved);
		cx.notify();
	}

	pub fn is_expanded(&self) -> bool {
		self.expanded
	}

	/// Whether the person can read and answer the open question here.
	pub fn shows_question(&self, cx: &App) -> bool {
		self.shows(PanelView::Changes) && self.changes.read(cx).shows_question()
	}

	fn tab(&self, view: PanelView, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let on = self.shows(view);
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
					.on_click(cx.listener(move |this, _, window, cx| this.show(view, window, cx))),
			)
			.when(attention, |tab| {
				let dot = dot(cx.theme().warn, 5.);
				tab.child(dot.absolute().top(px(4.)).right(px(4.)))
			})
	}

	/// The button that puts two views at once, or goes back to one. Only the views that are followed
	/// while doing something else have it.
	fn split_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		let is_split = self.below.is_some();
		let fits = match self.view {
			PanelView::Terminal => !self.terminals.read(cx).is_fresh(),
			PanelView::Preview => {
				let preview = self.preview.as_ref();
				preview.is_some_and(|preview| preview.read(cx).is_on())
			}
			PanelView::Changes | PanelView::Audit | PanelView::Files => false,
		};
		if !is_split && !fits {
			return None;
		}
		let name = if is_split {
			words::see_one(cx)
		} else {
			words::see_two(cx)
		};
		Some(
			icon_button("split", IconName::Rows, name)
				.size(26., 14.)
				.radius(6.)
				.selected(is_split)
				.hint(HintSide::Above, HintAlign::Right)
				.on_click(cx.listener(|this, _, window, cx| {
					if this.below.is_some() {
						return this.unsplit(window, cx);
					}
					let above = match this.view {
						PanelView::Terminal => this.last,
						view => view,
					};
					this.split(above, PanelView::Terminal, window, cx);
				}))
				.into_any_element(),
		)
	}

	/// What a view adds to the bar over it.
	fn tools(&self, view: PanelView, cx: &mut Context<Self>) -> Option<AnyElement> {
		match view {
			PanelView::Changes => self.changes_tools(cx),
			PanelView::Terminal => {
				if self.below.is_none() && self.terminals.read(cx).is_fresh() {
					return None;
				}
				// In a bar of its own they are as close as the buttons of the other.
				let gap = if self.below == Some(view) { 2. } else { 6. };
				let names = self
					.terminals
					.update(cx, |terminals, cx| terminals.names(gap, cx));
				Some(names.into_any_element())
			}
			PanelView::Preview => {
				let preview = self.preview.as_ref()?;
				let tools = preview.update(cx, |preview, cx| preview.tools(cx))?;
				Some(tools.into_any_element())
			}
			PanelView::Audit | PanelView::Files => None,
		}
	}

	fn changes_tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
		let changes = self.state.read(cx).changes(self.task);
		let (read, total) = (changes.read(), changes.files.len());
		if total == 0 {
			return None;
		}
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
				.child(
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
				.child(
					icon_button("expand", glyph, name)
						.size(26., 13.)
						.radius(6.)
						.hint(HintSide::Above, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.expanded = !this.expanded;
							this.moved(cx);
						})),
				)
				.into_any_element(),
		)
	}

	fn body(&self, view: PanelView, cx: &App) -> Option<AnyElement> {
		let fill = StyleRefinement::default().size_full();
		match view {
			PanelView::Changes if self.is_untouched(cx) => {
				Some(empty::changes(self.doing(cx), cx).into_any_element())
			}
			PanelView::Changes => Some(self.changes.clone().into_any_element()),
			PanelView::Terminal => Some(self.terminals.clone().cached(fill).into_any_element()),
			#[cfg(feature = "sample")]
			PanelView::Audit if cx.has_global::<crate::boards::Drawing>() => {
				Some(empty::drawn::audit(cx).into_any_element())
			}
			PanelView::Files => self.files.clone().map(|files| files.into_any_element()),
			PanelView::Preview => {
				let preview = self.preview.clone();
				preview.map(|preview| preview.into_any_element())
			}
			PanelView::Audit => None,
		}
	}

	/// It is known that no file changed: with a copy, that is known once it has been looked at.
	fn is_untouched(&self, cx: &App) -> bool {
		let state = self.state.read(cx);
		match state.known_changes(self.task) {
			Some(changes) => changes.files.is_empty(),
			None => {
				let task = state.world.task(self.task);
				task.is_some_and(|task| task.branch.is_none())
			}
		}
	}

	fn doing(&self, cx: &App) -> Option<String> {
		match &self.state.read(cx).world.task(self.task)?.state {
			TaskState::Working { doing } if !doing.is_empty() => Some(doing.clone()),
			_ => None,
		}
	}

	/// The second view, with a bar of its own. Its upper edge is what divides the two.
	fn below(&self, view: PanelView, cx: &mut Context<Self>) -> impl IntoElement + use<> {
		let theme = cx.theme();
		let bar = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(2.))
			.h(px(35.))
			.pl(px(8.))
			.pr(px(6.))
			.border_b_1()
			.border_color(theme.line_1)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.flex()
					.children(self.tools(view, cx)),
			)
			.child(
				icon_button("remove-below", IconName::Close, view.remove(cx))
					.size(26., 13.)
					.radius(6.)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.unsplit(window, cx))),
			);
		let accent = theme.accent;
		let divider = div()
			.id("divider")
			.role(Role::Splitter)
			.aria_label(words::resize(cx))
			.tab_index(0)
			.absolute()
			.top(px(-4.))
			.left_0()
			.right_0()
			.h(px(7.))
			.cursor(CursorStyle::ResizeUpDown)
			// To drag it takes the keyboard from nobody.
			.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
			.focus_visible(move |divider| divider.bg(accent.opacity(0.5)))
			.on_drag(Divider, |_, _, _, cx| cx.new(|_| Divider))
			.on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
				if event.click_count() == 2 {
					this.below_height = BELOW;
					cx.notify();
				}
			}))
			.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
				let by = match event.keystroke.key.as_str() {
					"up" => STEP,
					"down" => -STEP,
					_ => return,
				};
				cx.stop_propagation();
				this.below_height = (this.below_height + by).max(LEAST);
				cx.notify();
			}));
		div()
			.relative()
			.h(self.below_height)
			.min_h(LEAST)
			.flex()
			.flex_col()
			.border_t_1()
			.border_color(theme.line_2)
			.child(bar)
			.child(div().flex_1().min_h_0().children(self.body(view, cx)))
			.child(divider)
	}
}

impl Render for Panel {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let tabs: Vec<_> = PanelView::ALL.map(|view| self.tab(view, cx)).into();
		let tools = self.tools(self.view, cx);
		let split = self.split_button(cx);
		// The names of the terminals come before it, and what the other views have, after.
		let right = if self.view == PanelView::Terminal {
			[tools, split]
		} else {
			[split, tools]
		};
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
			.child(
				div()
					.ml_auto()
					.pl(px(8.))
					.min_w_0()
					.flex()
					.items_center()
					.gap(px(6.))
					.children(right.into_iter().flatten()),
			);
		let above = div().flex_1().min_h_0().children(self.body(self.view, cx));
		let mark = (self.view == PanelView::Changes).then(|| marks::mark(Mark::Changes, 0, cx));
		pane(false, cx)
			.size_full()
			.on_drag_move(cx.listener(|this, event: &DragMoveEvent<Divider>, _, cx| {
				let bounds = event.bounds;
				// The bar and the least of the view on top stay in sight.
				let most = bounds.size.height - px(37.) - LEAST;
				let height = bounds.bottom() - event.event.position.y;
				this.below_height = height.min(most).max(LEAST);
				cx.notify();
			}))
			.children(mark.flatten())
			.child(bar)
			.child(above.when(self.below.is_some(), |above| above.min_h(LEAST)))
			.children(self.below.map(|view| self.below(view, cx)))
	}
}
