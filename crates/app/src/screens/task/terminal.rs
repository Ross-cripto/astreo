//! The terminals of a task: their names in the bar of the panel, and the one in sight.
//!
//! Each screen comes straight from its terminal to the view that paints it. What the engine tells is
//! only which terminals there are.

mod picture;

use std::{sync::Arc, time::Duration};

use astreo_engine::{
	Command, TaskId,
	terminal::{Exit, Opened, Screen, Session, SessionId, Size, Stage, TerminalCommand},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TerminalInput, TerminalView,
	TextExt, button, field_area, icon_button, menu, menu_item, sheen,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, EventEmitter, Focusable, Hsla, Render, Role,
	ScrollHandle, StyleRefinement, Subscription, Task, Window, div, prelude::*, px,
};

use crate::{
	AppState, Changed, look,
	text::{halt, terminal as text},
};

use picture::{Picture, pass_on};

/// An instant that nobody has time to read about.
const SLOW: Duration = Duration::from_millis(400);

pub enum TerminalsEvent {
	/// The last one was closed.
	Empty,
}

pub struct TerminalsView {
	task: TaskId,
	state: Entity<AppState>,
	tabs: Vec<Tab>,
	shown: Option<SessionId>,
	/// The next that opens takes the keyboard: the person asked for it.
	wants_focus: bool,
	/// The first one was asked for, and the engine has not told of it yet.
	is_asked: bool,
	renaming: Option<Renaming>,
	names: ScrollHandle,
	/// The colours of the text and of the ground, as the programs were told.
	colors: [[u8; 3]; 2],
	_subscription: Subscription,
}

struct Tab {
	session: Session,
	view: Entity<TerminalView<Picture>>,
	/// What the view measures, for the terminal that opens once it is already on screen.
	size: Option<Size>,
	exit: Option<Exit>,
	/// The person wrote in it.
	is_used: bool,
	is_slow: bool,
	/// Brings its screens for as long as it is here.
	screens: Option<Task<()>>,
	_subscription: Subscription,
}

struct Renaming {
	id: SessionId,
	field: Entity<Field>,
	_subscription: Subscription,
}

impl EventEmitter<TerminalsEvent> for TerminalsView {}

impl TerminalsView {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscription = cx.subscribe_in(&state, window, move |this, _, event, window, cx| {
			if *event == Changed::Terminals(task) {
				this.load(window, cx);
			}
		});
		let mut this = Self {
			task,
			state,
			tabs: Vec::new(),
			shown: None,
			wants_focus: false,
			is_asked: false,
			renaming: None,
			names: ScrollHandle::new(),
			colors: colors(cx),
			_subscription: subscription,
		};
		this.load(window, cx);
		this
	}

	/// The person wants to write in it. The first time there is none, and one opens.
	pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		match self.tab() {
			Some(tab) => tab.view.focus_handle(cx).focus(window, cx),
			None if self.is_asked => {}
			None => {
				self.is_asked = true;
				self.open(cx);
			}
		}
	}

	pub fn open(&mut self, cx: &mut Context<Self>) {
		self.wants_focus = true;
		self.send(TerminalCommand::Open, cx);
	}

	/// One is about to open that was not asked for here.
	pub fn expect_one(&mut self) {
		self.is_asked = true;
		self.wants_focus = true;
	}

	pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
		let tab = self.tab();
		tab.is_some_and(|tab| tab.view.focus_handle(cx).is_focused(window))
	}

	/// Nothing has happened in it: there is only the first one, waiting.
	pub fn is_fresh(&self) -> bool {
		match &*self.tabs {
			[] => true,
			[only] => {
				let failed = matches!(only.session.stage, Stage::Failed(_));
				only.session.name.is_none() && !only.is_used && only.exit.is_none() && !failed
			}
			_ => false,
		}
	}

	fn send(&self, command: TerminalCommand, cx: &App) {
		let state = self.state.read(cx);
		state.send(Command::Terminal(self.task, command));
	}

	fn tab(&self) -> Option<&Tab> {
		self.tabs
			.iter()
			.find(|tab| Some(tab.session.id) == self.shown)
	}

	fn tab_mut(&mut self, id: SessionId) -> Option<&mut Tab> {
		self.tabs.iter_mut().find(|tab| tab.session.id == id)
	}

	fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let sessions = self.state.read(cx).terminals(self.task);
		let (was_empty, had_keyboard) = (self.tabs.is_empty(), self.has_keyboard(window, cx));
		let position = self
			.tabs
			.iter()
			.position(|tab| Some(tab.session.id) == self.shown);
		let mut old = std::mem::take(&mut self.tabs);
		for session in sessions.iter() {
			let known = old.iter().position(|tab| tab.session.id == session.id);
			let tab = match known {
				Some(at) => old.swap_remove(at),
				None => {
					// The newest is what the person, or what they asked for, has just opened.
					self.shown = Some(session.id);
					self.wants_focus |= had_keyboard;
					self.new_tab(session, window, cx)
				}
			};
			self.tabs.push(tab);
			self.bring(session, window, cx);
		}
		if !sessions.is_empty() {
			self.is_asked = false;
		}
		if self.tab().is_none() {
			let near = position.unwrap_or(0).min(self.tabs.len().saturating_sub(1));
			self.shown = self.tabs.get(near).map(|tab| tab.session.id);
			self.wants_focus |= had_keyboard;
		}
		if self
			.renaming
			.as_ref()
			.is_some_and(|it| sessions.iter().all(|session| session.id != it.id))
		{
			self.renaming = None;
		}
		if self.wants_focus
			&& let Some(tab) = self.tab()
		{
			tab.view.focus_handle(cx).focus(window, cx);
			self.wants_focus = false;
		}
		self.show_name();
		if self.tabs.is_empty() && !was_empty {
			cx.emit(TerminalsEvent::Empty);
		}
		cx.notify();
	}

	fn new_tab(&self, session: &Session, window: &mut Window, cx: &mut Context<Self>) -> Tab {
		let id = session.id;
		let view = cx.new(|cx| TerminalView::new(window, cx));
		let subscription = cx.subscribe(&view, move |this, _, input: &TerminalInput, cx| {
			this.did(id, input.clone(), cx);
		});
		cx.spawn(async move |this, cx| {
			cx.background_executor().timer(SLOW).await;
			this.update(cx, |this, cx| {
				if let Some(tab) = this.tab_mut(id) {
					tab.is_slow = true;
					cx.notify();
				}
			})
			.ok();
		})
		.detach();
		Tab {
			session: Session {
				stage: Stage::Opening,
				..session.clone()
			},
			view,
			size: None,
			exit: None,
			is_used: false,
			is_slow: false,
			screens: None,
			_subscription: subscription,
		}
	}

	/// Leaves a tab as the engine says it is.
	fn bring(&mut self, session: &Session, window: &Window, cx: &mut Context<Self>) {
		let [foreground, background] = self.colors;
		let Some(tab) = self.tab_mut(session.id) else {
			return;
		};
		let known = match &tab.session.stage {
			Stage::Open(opened) => Some(&opened.terminal),
			_ => None,
		};
		if let Stage::Open(opened) = &session.stage
			&& known.is_none_or(|known| !Arc::ptr_eq(known, &opened.terminal))
		{
			opened.terminal.colors(foreground, background);
			if let Some(size) = tab.size {
				opened.terminal.resize(size);
			}
			opened
				.terminal
				.focus(tab.view.focus_handle(cx).is_focused(window));
			tab.exit = None;
			tab.screens = Some(follow(session.id, opened, cx));
		}
		tab.session = session.clone();
	}

	fn arrived(&mut self, id: SessionId, screen: Arc<Screen>, cx: &mut Context<Self>) {
		let Some(tab) = self.tab_mut(id) else {
			return;
		};
		let exit = screen.exit;
		let is_other = tab.exit != exit;
		tab.exit = exit;
		tab.view
			.update(cx, |view, cx| view.set_picture(Picture(screen), cx));
		if is_other {
			cx.notify();
		}
	}

	/// The person did something on the view of a terminal.
	fn did(&mut self, id: SessionId, input: TerminalInput, cx: &mut Context<Self>) {
		let Some(tab) = self.tab_mut(id) else {
			return;
		};
		if let TerminalInput::Resize {
			columns,
			rows,
			cell_width,
			cell_height,
		} = input
		{
			tab.size = Some(Size {
				columns,
				rows,
				cell_width,
				cell_height,
			});
		}
		let Stage::Open(opened) = &tab.session.stage else {
			return;
		};
		let terminal = opened.terminal.clone();
		let writes = matches!(
			input,
			TerminalInput::Key { .. } | TerminalInput::Text(_) | TerminalInput::Paste(_)
		);
		if writes && tab.exit.is_some() {
			if matches!(&input, TerminalInput::Key { name, .. } if name == "enter") {
				self.send(TerminalCommand::Again(id), cx);
			}
			return;
		}
		if writes && !tab.is_used {
			tab.is_used = true;
			cx.notify();
		}
		pass_on(&terminal, input, cx);
	}

	pub fn show(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
		self.shown = Some(id);
		self.enter(window, cx);
		self.show_name();
		cx.notify();
	}

	fn show_name(&self) {
		let shown = self
			.tabs
			.iter()
			.position(|tab| Some(tab.session.id) == self.shown);
		if let Some(shown) = shown {
			self.names.scroll_to_item(shown);
		}
	}

	fn rename(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
		let Some(tab) = self.tab_mut(id) else {
			return;
		};
		let name = name(&tab.session, cx);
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
							this.send(TerminalCommand::Rename(id, text), cx);
						}
					}
					FieldEvent::Cancelled => this.renaming = None,
					_ => return,
				}
				if !matches!(event, FieldEvent::Blurred) {
					this.enter(window, cx);
				}
				cx.notify();
			});
		field.focus_handle(cx).focus(window, cx);
		self.renaming = Some(Renaming {
			id,
			field,
			_subscription: subscription,
		});
		cx.notify();
	}

	fn name_tab(&self, tab: &Tab, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let id = tab.session.id;
		let on = Some(id) == self.shown;
		let over = theme.fill_1;
		let ring = theme.accent;
		let shape = move |on: bool| {
			div()
				.flex_none()
				.flex()
				.items_center()
				.h(px(26.))
				.max_w(px(180.))
				.px(px(8.))
				.rounded(px(6.))
				.when(on, |tab| tab.bg(theme.fill_3).text_color(theme.text_1))
				.when(!on, |tab| {
					tab.text_color(theme.text_2).hover(move |tab| tab.bg(over))
				})
		};
		if let Some(renaming) = self.renaming.as_ref().filter(|it| it.id == id) {
			return shape(true)
				.w(px(140.))
				.child(
					field_area(&renaming.field, cx)
						.flex_1()
						.min_w_0()
						.child(renaming.field.clone()),
				)
				.into_any_element();
		}
		let name = name(&tab.session, cx);
		let label = div().min_w_0().truncate().child(name.clone());
		if !on {
			return shape(false)
				.id(("terminal", id.0))
				.role(Role::Tab)
				.aria_label(name)
				.tab_index(0)
				.focus_visible(move |tab| tab.bg(over).border_1().border_color(ring))
				.child(label)
				.on_click(cx.listener(move |this, _, window, cx| this.show(id, window, cx)))
				.into_any_element();
		}
		let this = cx.entity();
		let renamed = this.clone();
		menu(("terminal", id.0), name, shape(true).child(label))
			.by_keyboard()
			.item(menu_item(text::rename(cx), move |window, cx| {
				renamed.update(cx, |this, cx| this.rename(id, window, cx));
			}))
			.item(
				menu_item(text::close(cx), move |_, cx| {
					this.update(cx, |this, cx| {
						this.wants_focus = this.tabs.len() > 1;
						this.send(TerminalCommand::Close(id), cx);
					});
				})
				.danger(),
			)
			.into_any_element()
	}

	/// Their names and the button for one more. `gap` is the one of the bar they are in.
	pub fn names(&self, gap: f32, cx: &mut Context<Self>) -> Div {
		let names: Vec<_> = self.tabs.iter().map(|tab| self.name_tab(tab, cx)).collect();
		div()
			.min_w_0()
			.flex()
			.items_center()
			.gap(px(gap))
			.child(
				div()
					.id("terminals")
					.role(Role::TabList)
					.min_w_0()
					.flex()
					.items_center()
					.gap(px(gap))
					.overflow_x_scroll()
					.track_scroll(&self.names)
					.children(names),
			)
			.child(
				icon_button("another-terminal", IconName::Plus, text::another(cx))
					.size(26., 13.)
					.radius(6.)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(cx.listener(|this, _, _, cx| this.open(cx))),
			)
	}

	/// What ran has ended: how, and the way to run it once more.
	fn end(&self, tab: &Tab, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let (said, ink) = match tab.exit? {
			Exit::Code(0) => (text::ended(cx).to_owned(), theme.text_2),
			Exit::Code(code) => (text::ended_with(code, cx), theme.warn_ink),
			Exit::Signal(signal) => (text::ended_by(signal, cx), theme.warn_ink),
		};
		let id = tab.session.id;
		Some(
			div()
				.flex_none()
				.flex()
				.items_center()
				.h(px(41.))
				.pl(px(16.))
				.pr(px(7.))
				.border_t_1()
				.border_color(theme.line_1)
				.child(
					div()
						.flex_1()
						.min_w_0()
						.truncate()
						.text_color(ink)
						.child(said),
				)
				.child(
					button("again", text::again(cx))
						.key("⏎")
						.on_click(cx.listener(move |this, _, window, cx| {
							this.send(TerminalCommand::Again(id), cx);
							this.enter(window, cx);
						})),
				),
		)
	}
}

/// Takes the screens of a terminal to its view.
fn follow(id: SessionId, opened: &Opened, cx: &mut Context<TerminalsView>) -> Task<()> {
	let screens = opened.screens.clone();
	cx.spawn(async move |this, cx| {
		while let Ok(screen) = screens.recv().await {
			let shown = this.update(cx, |this, cx| this.arrived(id, screen, cx));
			if shown.is_err() {
				return;
			}
		}
	})
}

fn name(session: &Session, cx: &App) -> String {
	match (&session.name, session.number) {
		(Some(name), _) => name.to_string(),
		(None, 1) => text::console(cx).to_owned(),
		(None, number) => text::console_number(number, cx),
	}
}

fn colors(cx: &App) -> [[u8; 3]; 2] {
	let theme = cx.theme();
	[theme.text_2, theme.pane].map(|color: Hsla| {
		let color = color.to_rgb();
		[color.r, color.g, color.b].map(|part| (part * 255.).round() as u8)
	})
}

impl Render for TerminalsView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let now = colors(cx);
		if self.colors != now {
			self.colors = now;
			for tab in &self.tabs {
				if let Stage::Open(opened) = &tab.session.stage {
					opened.terminal.colors(now[0], now[1]);
				}
			}
		}
		let theme = cx.theme();
		let body = div().size_full().flex().flex_col();
		let Some(tab) = self.tab() else {
			return body;
		};
		if let Stage::Failed(why) = &tab.session.stage {
			let (world, now) = (self.state.read(cx).world.clone(), self.state.read(cx).now);
			let agent = world.task(self.task).map(|task| task.agent);
			let said = halt::say_halt(why, agent.map_or("", look::agent_name), now, cx);
			let id = tab.session.id;
			let again = said.again.map(|again| {
				let again = button("again", again).height(32.).on_click(cx.listener(
					move |this, _, window, cx| {
						this.send(TerminalCommand::Again(id), cx);
						this.enter(window, cx);
					},
				));
				div().mt(px(16.)).child(again)
			});
			return body.child(
				super::empty::column()
					// The keyboard stays here, for the keys of the task and the button.
					.track_focus(&tab.view.focus_handle(cx))
					.child(super::empty::title(said.what).mt_0())
					.children(said.detail.map(|it| super::empty::subtitle(it, cx)))
					.children(again),
			);
		}
		let is_slow = tab.is_slow && matches!(tab.session.stage, Stage::Opening);
		let view = tab
			.view
			.clone()
			.cached(StyleRefinement::default().size_full());
		body.child(
			div()
				.relative()
				.flex_1()
				.min_h_0()
				.child(view)
				.when(is_slow, |body| {
					body.child(
						div()
							.absolute()
							.top(px(12.))
							.left(px(16.))
							.mono()
							.type_size(12.5, 19.)
							.child(sheen(
								div().text_color(theme.text_3).child(text::opening(cx)),
							)),
					)
				}),
		)
		.children(self.end(tab, cx))
	}
}
