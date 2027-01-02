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
use serde::{Deserialize, Serialize};

use super::{
	audit::{AuditEvent, AuditView},
	changes::{ChangesEvent, ChangesView},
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
	changes: Entity<ChangesView>,
	audit: Entity<AuditView>,
	/// Made when the person first looks at them.
	files: Option<Entity<TaskFiles>>,
	preview: Option<Entity<Preview>>,
	terminals: Entity<TerminalsView>,
	_subscriptions: [Subscription; 5],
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
		let audit = cx.new(|cx| AuditView::new(task, state.clone(), cx));
		let changes = cx.new(|cx| ChangesView::new(task, state.clone(), window, cx));
		let terminals = cx.new(|cx| TerminalsView::new(task, state.clone(), window, cx));
		let subscriptions = [
			cx.subscribe(&state, move |_, _, event, cx| match event {
				Changed::Conversation(id)
				| Changed::Changes(id)
				| Changed::Review(id)
				| Changed::Web(id)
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
			cx.subscribe(&audit, |this, _, event, cx| {
				let AuditEvent::Read(path) = event;
				this.read(path.as_deref(), cx);
			}),
			cx.subscribe(&changes, |this, _, event, cx| match event {
				ChangesEvent::Smaller => this.make_smaller(cx),
			}),
		];
		Self {
			changes,
			audit,
			files: None,
			preview: None,
			terminals,
			task,
			state,
			view: PanelView::default(),
			below: None,
			below_height: BELOW,
			last: PanelView::default(),
			_subscriptions: subscriptions,
		}
	}

	/// What it shows, for the next time the app opens. The terminals don't live until then.
	pub(super) fn left(&self) -> (PanelView, Option<PanelView>) {
		let lasts = |view: &PanelView| *view != PanelView::Terminal;
		let view = Some(self.view).filter(lasts).unwrap_or(self.last);
		(
			view,
			self.below.filter(lasts).filter(|below| *below != view),
		)
	}

	/// Shows again what it did, with the keyboard where it is.
	pub(super) fn bring_back(
		&mut self,
		view: PanelView,
		below: Option<PanelView>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let shown = [Some(view), below];
		if shown.contains(&Some(PanelView::Files)) {
			self.files(window, cx);
		}
		if shown.contains(&Some(PanelView::Preview)) {
			self.preview(window, cx);
		}
		(self.view, self.below, self.last) = (view, below, view);
		self.moved(cx);
	}

	/// Puts a view in sight, in the place of the one on top, and the keyboard in it if it is one to
	/// write in.
	pub fn show(&mut self, view: PanelView, window: &mut Window, cx: &mut Context<Self>) {
		if view == PanelView::Files {
			let files = self.files(window, cx);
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
			self.set_expanded(false, cx);
		}
		if view != PanelView::Terminal {
			self.last = view;
		}
		self.moved(cx);
	}

	fn files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<TaskFiles> {
		let (task, state) = (self.task, self.state.clone());
		self.files
			.get_or_insert_with(|| cx.new(|cx| TaskFiles::new(task, state, window, cx)))
			.clone()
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

	/// Gives the changes the whole window, or only the side of the conversation.
	pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
		self.changes
			.update(cx, |changes, cx| changes.set_wide(expanded, cx));
		self.moved(cx);
	}

	pub fn make_smaller(&mut self, cx: &mut Context<Self>) {
		self.set_expanded(false, cx);
		cx.emit(PanelEvent::Left);
	}

	/// Shows the changes, from a file on if there is one.
	pub fn read(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
		if let Some(path) = path {
			self.changes
				.update(cx, |changes, cx| changes.show(path, cx));
		}
		self.look_at(PanelView::Changes, cx);
	}

	/// Shows one line of a file: in the changes if it changed, and in the file if not.
	pub fn open_line(
		&mut self,
		path: &str,
		number: u32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let changes = self.state.read(cx).changes(self.task);
		if changes.files.iter().any(|file| file.path == path) {
			self.changes
				.update(cx, |changes, cx| changes.show_line(path, number, cx));
			return self.look_at(PanelView::Changes, cx);
		}
		self.show(PanelView::Files, window, cx);
		if let Some(files) = &self.files {
			let path = path.to_owned();
			files.update(cx, |files, cx| files.open_at(path, number, window, cx));
		}
	}

	/// Shows a file as it is.
	pub fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
		self.show(PanelView::Files, window, cx);
		if let Some(files) = &self.files {
			let path = path.to_owned();
			files.update(cx, |files, cx| files.open(path, window, cx));
		}
	}

	#[cfg(all(test, feature = "sample"))]
	pub fn in_sight(&self) -> (PanelView, Option<Entity<TaskFiles>>) {
		(self.view, self.files.clone())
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
		self.set_expanded(false, cx);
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
								.child(progress_dashes(read, total, 14., cx)),
						),
				)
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

	fn body(&self, view: PanelView, cx: &App) -> Option<AnyElement> {
		let fill = StyleRefinement::default().size_full();
		match view {
			PanelView::Changes if self.is_untouched(cx) => {
				Some(empty::changes(self.doing(cx), cx).into_any_element())
			}
			PanelView::Changes => Some(self.changes.clone().into_any_element()),
			PanelView::Terminal => Some(self.terminals.clone().cached(fill).into_any_element()),
			PanelView::Files => self.files.clone().map(|files| files.into_any_element()),
			PanelView::Audit => Some(self.audit.clone().into_any_element()),
			PanelView::Preview => {
				let preview = self.preview.clone();
				preview.map(|preview| preview.into_any_element())
			}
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
		if self.is_expanded(cx) {
			let changes = self.body(PanelView::Changes, cx);
			return pane(true, cx).size_full().children(changes);
		}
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
			.relative()
			.children(
				(self.view == PanelView::Audit)
					.then(|| marks::mark(Mark::Audit, 0, cx))
					.flatten(),
			)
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
