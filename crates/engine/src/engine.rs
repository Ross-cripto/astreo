use std::{collections::HashMap, sync::Arc, thread, time::SystemTime};

use async_channel::{Receiver, Sender, WeakSender};

use crate::{
	BotId, Changes, Conversation, Entry, Need, QuestionId, Task, TaskId, TaskState, World,
};

/// What the window asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
	/// Send what is inside a task, now and each time it changes.
	OpenTask(TaskId),
	/// Take a task out of the list.
	CloseTask(TaskId),
	/// Bring back the last task that was closed.
	UndoClose,
	/// Say something to the agent of a task.
	Say {
		task: TaskId,
		text: String,
	},
	Answer {
		task: TaskId,
		question: QuestionId,
		text: String,
	},
	/// Tick a changed file as read or not.
	MarkRead {
		task: TaskId,
		path: String,
		read: bool,
	},
	PinBot {
		bot: BotId,
		pinned: bool,
	},
}

/// What the engine tells. Each brings all there is of its kind, so the last one is enough.
#[derive(Clone, Debug)]
pub enum Update {
	World(Arc<World>),
	Conversation(TaskId, Arc<Conversation>),
	Changes(TaskId, Arc<Changes>),
}

/// The way in to the engine's thread, which ends when the last copy of this is gone.
#[derive(Clone)]
pub struct Engine {
	inbox: Sender<Message>,
}

pub(crate) enum Message {
	Command(Command),
	/// What to do with what some work outside the thread found out.
	Apply(Box<dyn FnOnce(&mut State) + Send>),
}

impl Engine {
	pub fn start(data: Data) -> (Self, Receiver<Update>) {
		let (inbox, messages) = async_channel::unbounded();
		let (updates, outbox) = async_channel::unbounded();
		let state = State {
			data,
			updates,
			inbox: inbox.downgrade(),
			closed: None,
		};
		thread::Builder::new()
			.name("engine".into())
			.spawn(move || state.run(&messages))
			.expect("the system can start a thread");
		(Self { inbox }, outbox)
	}

	/// Asks for something. What comes of it arrives as an [`Update`].
	pub fn send(&self, command: Command) {
		// The thread only ends after every sender is gone, so there is someone to hear it.
		self.inbox.try_send(Message::Command(command)).ok();
	}
}

/// All there is when the engine starts.
#[derive(Clone, Debug, Default)]
pub struct Data {
	pub world: World,
	pub conversations: HashMap<TaskId, Arc<Conversation>>,
	pub changes: HashMap<TaskId, Arc<Changes>>,
}

/// What the engine's thread owns. Each part of the engine adds its own `impl State` in its file.
pub(crate) struct State {
	pub(crate) data: Data,
	updates: Sender<Update>,
	/// Weak, so the thread ends with the last [`Engine`].
	inbox: WeakSender<Message>,
	closed: Option<Closed>,
}

/// Lets work outside the engine's thread change what the thread owns, as many times as it needs.
#[derive(Clone)]
pub(crate) struct Back(WeakSender<Message>);

impl Back {
	/// Runs `change` in the engine's thread. Returns false when the engine is gone, and the work should end.
	pub(crate) fn apply(&self, change: impl FnOnce(&mut State) + Send + 'static) -> bool {
		self.0
			.upgrade()
			.is_some_and(|inbox| inbox.try_send(Message::Apply(Box::new(change))).is_ok())
	}
}

/// A task that was just closed, and where it was.
struct Closed {
	project: usize,
	position: usize,
	task: Arc<Task>,
}

impl State {
	fn run(mut self, messages: &Receiver<Message>) {
		self.tell_world();
		while let Ok(message) = messages.recv_blocking() {
			match message {
				Message::Command(command) => self.handle(command),
				Message::Apply(change) => change(&mut self),
			}
		}
	}

	pub(crate) fn back(&self) -> Back {
		Back(self.inbox.clone())
	}

	/// Does slow work, such as reading a repository, in a thread of its own, and then `apply` with
	/// what came of it. The engine's own thread never waits for a disk, a process or the network.
	pub(crate) fn work<T: Send + 'static>(
		&self,
		name: &str,
		work: impl FnOnce() -> T + Send + 'static,
		apply: impl FnOnce(&mut State, T) + Send + 'static,
	) {
		let back = self.back();
		thread::Builder::new()
			.name(name.into())
			.spawn(move || {
				let found = work();
				back.apply(move |state| apply(state, found));
			})
			.expect("the system can start a thread");
	}

	fn handle(&mut self, command: Command) {
		match command {
			Command::OpenTask(task) => {
				self.tell_conversation(task);
				self.tell_changes(task);
			}
			Command::CloseTask(task) => self.close(task),
			Command::UndoClose => self.undo_close(),
			Command::Say { task, text } => self.say(task, text),
			Command::Answer {
				task,
				question,
				text,
			} => self.answer(task, question, text),
			Command::MarkRead { task, path, read } => self.mark_read(task, &path, read),
			Command::PinBot { bot, pinned } => {
				if let Some(bot) = self
					.data
					.world
					.bots
					.iter_mut()
					.find(|known| known.id == bot)
				{
					Arc::make_mut(bot).pinned = pinned;
					self.tell_world();
				}
			}
		}
	}

	fn close(&mut self, id: TaskId) {
		for (project, known) in self.data.world.projects.iter_mut().enumerate() {
			if let Some(position) = known.tasks.iter().position(|task| task.id == id) {
				let task = Arc::make_mut(known).tasks.remove(position);
				self.closed = Some(Closed {
					project,
					position,
					task,
				});
				self.tell_world();
				return;
			}
		}
	}

	fn undo_close(&mut self) {
		let Some(Closed {
			project,
			position,
			task,
		}) = self.closed.take()
		else {
			return;
		};
		if let Some(project) = self.data.world.projects.get_mut(project) {
			let tasks = &mut Arc::make_mut(project).tasks;
			tasks.insert(position.min(tasks.len()), task);
			self.tell_world();
		}
	}

	fn say(&mut self, task: TaskId, text: String) {
		let conversation = Arc::make_mut(self.data.conversations.entry(task).or_default());
		conversation.entries.push(Arc::new(Entry::Person { text }));
		self.tell_conversation(task);
	}

	fn answer(&mut self, task: TaskId, question: QuestionId, text: String) {
		let Some(conversation) = self.data.conversations.get_mut(&task) else {
			return;
		};
		let conversation = Arc::make_mut(conversation);
		for entry in &mut conversation.entries {
			if let Entry::Question(asked) = &**entry
				&& asked.id == question
			{
				let asked = crate::Question {
					answer: Some(text.clone()),
					..asked.clone()
				};
				*entry = Arc::new(Entry::Question(asked));
			}
		}
		self.tell_conversation(task);
		self.change_task(task, |task| {
			if let TaskState::Waiting(Need::Answer | Need::Review { question: true }) = task.state {
				task.state = TaskState::Waiting(Need::Review { question: false });
				task.changed_at = SystemTime::now();
			}
		});
	}

	fn mark_read(&mut self, task: TaskId, path: &str, read: bool) {
		let Some(changes) = self.data.changes.get_mut(&task) else {
			return;
		};
		if let Some(file) = Arc::make_mut(changes)
			.files
			.iter_mut()
			.find(|file| file.path == path)
		{
			Arc::make_mut(file).read = read;
			self.tell_changes(task);
		}
	}

	pub(crate) fn change_task(&mut self, id: TaskId, change: impl FnOnce(&mut Task)) {
		for project in &mut self.data.world.projects {
			if let Some(position) = project.tasks.iter().position(|task| task.id == id) {
				change(Arc::make_mut(&mut Arc::make_mut(project).tasks[position]));
				self.tell_world();
				return;
			}
		}
	}

	pub(crate) fn tell_world(&self) {
		self.tell(Update::World(Arc::new(self.data.world.clone())));
	}

	pub(crate) fn tell_conversation(&self, task: TaskId) {
		if let Some(conversation) = self.data.conversations.get(&task) {
			self.tell(Update::Conversation(task, conversation.clone()));
		}
	}

	pub(crate) fn tell_changes(&self, task: TaskId) {
		if let Some(changes) = self.data.changes.get(&task) {
			self.tell(Update::Changes(task, changes.clone()));
		}
	}

	pub(crate) fn tell(&self, update: Update) {
		// Nobody listens once the window is gone, and the thread is about to end.
		self.updates.try_send(update).ok();
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{Agent, Look, Origin, Project, ProjectId};

	fn engine() -> (Engine, Receiver<Update>) {
		let task = |id, title: &str| {
			Arc::new(Task {
				id: TaskId(id),
				project: ProjectId(1),
				title: title.into(),
				agent: Agent::Claude,
				state: TaskState::Done,
				changed_at: SystemTime::UNIX_EPOCH,
				branch: None,
			})
		};
		let project = Project {
			id: ProjectId(1),
			name: "recetario".into(),
			path: "/recetario".into(),
			look: Look::ALL[0],
			origin: Origin::Own,
			tasks: vec![task(1, "one"), task(2, "two"), task(3, "three")],
		};
		let world = World {
			projects: vec![Arc::new(project)],
			bots: Vec::new(),
		};
		Engine::start(Data {
			world,
			..Data::default()
		})
	}

	fn next_titles(updates: &Receiver<Update>) -> Vec<String> {
		match updates.recv_blocking() {
			Ok(Update::World(world)) => world.tasks().map(|task| task.title.clone()).collect(),
			other => panic!("expected the world, got {other:?}"),
		}
	}

	#[test]
	fn a_closed_task_comes_back_to_its_place() {
		let (engine, updates) = engine();
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
		engine.send(Command::CloseTask(TaskId(2)));
		assert_eq!(next_titles(&updates), ["one", "three"]);
		engine.send(Command::UndoClose);
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
	}

	#[test]
	fn work_outside_the_thread_comes_back_to_it() {
		let (engine, updates) = engine();
		next_titles(&updates);
		let start = Message::Apply(Box::new(|state| {
			state.work(
				"test",
				|| "renamed",
				|state, title| state.change_task(TaskId(1), |task| task.title = title.into()),
			);
		}));
		engine.inbox.try_send(start).unwrap();
		assert_eq!(next_titles(&updates), ["renamed", "two", "three"]);
	}

	#[test]
	fn the_thread_ends_with_the_last_engine() {
		let (engine, updates) = engine();
		next_titles(&updates);
		drop(engine);
		assert!(updates.recv_blocking().is_err());
	}

	#[test]
	fn what_the_person_says_is_in_the_conversation() {
		let (engine, updates) = engine();
		next_titles(&updates);
		engine.send(Command::Say {
			task: TaskId(1),
			text: "hello".into(),
		});
		let Ok(Update::Conversation(TaskId(1), conversation)) = updates.recv_blocking() else {
			panic!("expected the conversation");
		};
		assert_eq!(
			*conversation.entries[0],
			Entry::Person {
				text: "hello".into()
			}
		);
	}
}
