//! What the window knows: the last the engine told, and where the person is.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{Changes, Command, Conversation, Engine, Task, TaskId, Update, World};
use gpui::{Context, EventEmitter, TaskExt};

/// The one place the views read from. A view subscribes to it and redraws only for the
/// [`Changed`] that touches what it shows.
pub struct AppState {
	engine: Engine,
	pub world: Arc<World>,
	conversations: HashMap<TaskId, Arc<Conversation>>,
	changes: HashMap<TaskId, Arc<Changes>>,
	pub screen: Screen,
	pub sidebar_open: bool,
	/// The task just closed, while it can be brought back.
	pub closed: Option<Arc<Task>>,
	/// What the times on screen count from. It moves on its own.
	pub now: SystemTime,
}

/// What the main area shows. A new screen is a variant here, a file in `screens` and its arm in
/// [`Workspace`](crate::Workspace).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
	#[default]
	Empty,
	Task(TaskId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
	World,
	Conversation(TaskId),
	Changes(TaskId),
	/// The person went somewhere else.
	Screen,
	/// The sidebar was shown or hidden.
	Layout,
	/// The times on screen are old.
	Time,
}

impl EventEmitter<Changed> for AppState {}

const TIME_MOVES: Duration = Duration::from_secs(20);
const UNDO_LASTS: Duration = Duration::from_secs(8);

impl AppState {
	pub fn new(engine: Engine, cx: &mut Context<Self>) -> Self {
		cx.spawn(async move |state, cx| {
			loop {
				cx.background_executor().timer(TIME_MOVES).await;
				let moved = state.update(cx, |state, cx| state.set_now(SystemTime::now(), cx));
				if moved.is_err() {
					return;
				}
			}
		})
		.detach();
		Self {
			engine,
			world: Arc::default(),
			conversations: HashMap::new(),
			changes: HashMap::new(),
			screen: Screen::default(),
			sidebar_open: true,
			closed: None,
			now: SystemTime::now(),
		}
	}

	pub(crate) fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
		match update {
			Update::World(world) => {
				self.world = world;
				if let Screen::Task(task) = self.screen
					&& self.world.task(task).is_none()
				{
					self.open(Screen::Empty, cx);
				}
				cx.emit(Changed::World);
			}
			Update::Conversation(task, conversation) => {
				self.conversations.insert(task, conversation);
				cx.emit(Changed::Conversation(task));
			}
			Update::Changes(task, changes) => {
				self.changes.insert(task, changes);
				cx.emit(Changed::Changes(task));
			}
		}
	}

	pub fn send(&self, command: Command) {
		self.engine.send(command);
	}

	pub fn conversation(&self, task: TaskId) -> Arc<Conversation> {
		self.conversations.get(&task).cloned().unwrap_or_default()
	}

	pub fn changes(&self, task: TaskId) -> Arc<Changes> {
		self.changes.get(&task).cloned().unwrap_or_default()
	}

	pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		if self.screen == screen {
			return;
		}
		if let Screen::Task(task) = screen {
			self.send(Command::OpenTask(task));
		}
		self.screen = screen;
		cx.emit(Changed::Screen);
	}

	pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
		self.sidebar_open = !self.sidebar_open;
		cx.emit(Changed::Layout);
	}

	/// Takes a task out of the list, with a while to think twice.
	pub fn close_task(&mut self, id: TaskId, cx: &mut Context<Self>) {
		let Some(task) = self.world.task(id).cloned() else {
			return;
		};
		self.send(Command::CloseTask(id));
		self.closed = Some(task.clone());
		cx.emit(Changed::World);
		cx.spawn(async move |state, cx| {
			cx.background_executor().timer(UNDO_LASTS).await;
			state.update(cx, |state, cx| {
				if state.closed.as_ref().is_some_and(|last| last.id == task.id) {
					state.closed = None;
					cx.emit(Changed::World);
				}
			})
		})
		.detach_and_log_err(cx);
	}

	pub fn undo_close(&mut self, cx: &mut Context<Self>) {
		if self.closed.take().is_some() {
			self.send(Command::UndoClose);
			cx.emit(Changed::World);
		}
	}

	pub fn set_now(&mut self, now: SystemTime, cx: &mut Context<Self>) {
		self.now = now;
		cx.emit(Changed::Time);
	}
}
