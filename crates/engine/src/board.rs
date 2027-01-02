//! Every task at once: what its card says, which ones are closed, which are open side by side and
//! which have a place to run.

use std::{collections::HashMap, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{
	BotId, Changes, Conversation, Entry, Need, ProjectId, QuestionId, Step, Task, TaskId,
	TaskState, Update, World,
	bots::{Schedule, Tells},
	engine::State,
	plan::{PlanState, Reason},
};

/// How many tasks run at the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TasksAtOnce(pub u8);

impl Default for TasksAtOnce {
	fn default() -> Self {
		Self(4)
	}
}

/// Which of the tasks that want to run do, and which wait for a place, each in the order they came.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
	pub running: Vec<TaskId>,
	pub waiting: Vec<TaskId>,
}

/// The tasks that want to run are the working ones. Who got there first keeps the place; a limit of
/// zero is taken as one, or nothing would ever run.
pub fn places(world: &World, limit: TasksAtOnce) -> Places {
	let mut wanting: Vec<&Arc<Task>> = world
		.tasks()
		.filter(|task| matches!(task.state, TaskState::Working { .. }))
		.collect();
	wanting.sort_by_key(|task| (task.changed_at, task.id));
	let mut running: Vec<TaskId> = wanting.iter().map(|task| task.id).collect();
	let waiting = running.split_off(running.len().min(usize::from(limit.0.max(1))));
	Places { running, waiting }
}

/// What the board says of the tasks, beyond what the [`World`] does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Board {
	/// Only of the tasks something is known about.
	pub cards: HashMap<TaskId, Arc<Card>>,
	/// The last closed first.
	pub closed: Vec<ClosedTask>,
	pub bot_tasks: Vec<BotTask>,
	pub side: SideBySide,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
	/// What the agent says of it, longer than the line of the sidebar.
	pub note: Option<String>,
	pub question: Option<Asked>,
	/// A plan waits to be approved, and why it has to be.
	pub plan: Option<Vec<Reason>>,
	/// What nobody has checked of finished work.
	pub unchecked: Option<usize>,
	pub changed: Option<Changed>,
	pub tests: Option<usize>,
	/// Steps of its plan done, and how many there are.
	pub progress: Option<(usize, usize)>,
	pub merged: bool,
	/// Its pull request can be opened now.
	pub can_open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asked {
	pub id: QuestionId,
	pub options: Vec<String>,
	pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
	pub added: usize,
	pub removed: usize,
	pub files: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosedTask {
	pub task: Arc<Task>,
	pub at: SystemTime,
	pub card: Arc<Card>,
}

/// Something a bot does on its own, every so often.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotTask {
	pub bot: BotId,
	pub project: Option<ProjectId>,
	pub title: String,
	/// When it is next done.
	pub at: SystemTime,
	/// Only the sample writes it.
	pub note: String,
	/// What the card of a real job says.
	#[serde(default)]
	pub job: Option<LastRun>,
}

/// When a job is done and how it went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastRun {
	pub when: Schedule,
	pub tells: Tells,
	/// Nothing before the first time.
	pub good: Option<bool>,
}

/// The tasks open side by side, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideBySide {
	pub tasks: Vec<TaskId>,
	pub focused: Option<TaskId>,
	pub one_at_a_time: bool,
}

impl SideBySide {
	/// The one in focus, which is the first when none was chosen or the chosen one is gone.
	pub fn in_focus(&self) -> Option<TaskId> {
		self.focused
			.filter(|task| self.tasks.contains(task))
			.or_else(|| self.tasks.first().copied())
	}
}

/// What the window asks about the board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BoardCommand {
	/// Send the board, now and each time it changes.
	Watch,
	SetSide(SideBySide),
	/// Add a task beside the others, and focus it.
	ShowBeside(TaskId),
	/// Bring a closed task back to its project.
	Reopen(TaskId),
}

/// What there is to start with besides what the world says.
#[derive(Clone, Debug, Default)]
pub struct BoardData {
	/// Cards told as they are while their task stays in that state.
	pub cards: HashMap<TaskId, (TaskState, Arc<Card>)>,
	pub closed: Vec<ClosedTask>,
	pub bot_tasks: Vec<BotTask>,
	pub side: SideBySide,
}

#[derive(Default)]
pub(crate) struct BoardState {
	watched: bool,
	told: Option<Arc<Board>>,
	/// The card of each conversation as it was last read, so one is read once for each change.
	read: HashMap<TaskId, Read>,
}

struct Read {
	conversation: Arc<Conversation>,
	changes: Option<Arc<Changes>>,
	working: bool,
	card: Arc<Card>,
}

const CLOSED_SHOWN: usize = 200;

impl State {
	pub(crate) fn board_command(&mut self, command: BoardCommand) {
		match command {
			BoardCommand::Watch => {
				self.board.watched = true;
				self.board.told = None;
				self.load_moving_conversations();
			}
			BoardCommand::SetSide(side) => self.set_side(side),
			BoardCommand::ShowBeside(task) => {
				let mut side = self.data.board.side.clone();
				if !side.tasks.contains(&task) {
					side.tasks.push(task);
				}
				side.focused = Some(task);
				self.set_side(side);
			}
			BoardCommand::Reopen(task) => self.reopen(task),
		}
	}

	/// Brings what was kept of the closed tasks and of those side by side.
	pub(crate) fn load_board(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		match kept(store.db()) {
			Ok((closed, side)) => {
				self.data.board.closed = closed;
				self.data.board.side = side;
			}
			Err(error) => self.tell(Update::Failed(crate::StoreError::from(error).into())),
		}
	}

	fn load_moving_conversations(&mut self) {
		let moving: Vec<TaskId> = self
			.data
			.world
			.tasks()
			.filter(|task| !matches!(task.state, TaskState::Done))
			.map(|task| task.id)
			.collect();
		for task in moving {
			self.load_conversation(task);
			self.load_review(task);
		}
	}

	fn set_side(&mut self, mut side: SideBySide) {
		let mut seen = Vec::new();
		side.tasks.retain(|task| {
			let new = !seen.contains(task) && self.data.world.task(*task).is_some();
			seen.push(*task);
			new
		});
		if let Some(store) = &self.store {
			let value = serde_json::to_string(&side).expect("plain data");
			let written = store.db().execute(
				"INSERT OR REPLACE INTO side_by_side (id, value) VALUES (0, ?1)",
				[value],
			);
			if let Err(error) = written {
				self.tell(Update::Failed(crate::StoreError::from(error).into()));
			}
		}
		self.data.board.side = side;
	}

	pub(crate) fn keep_closed(&mut self, task: &Arc<Task>) {
		let card = self.card_left(task.id);
		let closed = &mut self.data.board.closed;
		closed.insert(
			0,
			ClosedTask {
				task: task.clone(),
				at: SystemTime::now(),
				card,
			},
		);
		closed.truncate(CLOSED_SHOWN);
	}

	/// What the card of a task that is closed goes on saying, kept for another day.
	fn card_left(&mut self, task: TaskId) -> Arc<Card> {
		let seen = self.data.board.cards.get(&task).map(|(_, card)| card);
		let seen = seen.or_else(|| self.board.read.get(&task).map(|read| &read.card));
		let mut card = match seen {
			Some(card) => Card::clone(card),
			None => {
				self.load_conversation(task);
				let changes = self.data.changes.get(&task).map(|it| &**it);
				let conversation = self.data.conversations.get(&task);
				conversation.map_or_else(Card::default, |it| card_of(it, changes, false))
			}
		};
		// Nothing waits for an answer in a task that is closed.
		(card.question, card.plan) = (None, None);
		card.merged |= self.is_merged(task);
		if let Some(store) = &self.store {
			let value = serde_json::to_string(&card).expect("plain data");
			let written = store.db().execute(
				"INSERT OR REPLACE INTO closed_cards (task, card) VALUES (?1, ?2)",
				rusqlite::params![task.0, value],
			);
			if let Err(error) = written {
				self.tell(Update::Failed(crate::StoreError::from(error).into()));
			}
		}
		Arc::new(card)
	}

	pub(crate) fn forget_kept(&mut self, task: TaskId) {
		self.data
			.board
			.closed
			.retain(|closed| closed.task.id != task);
	}

	fn reopen(&mut self, id: TaskId) {
		let closed = &self.data.board.closed;
		let task = match closed.iter().find(|closed| closed.task.id == id) {
			Some(closed) => closed.task.clone(),
			// It was closed before the ones the board shows.
			None => match self.store.as_ref().map(|store| store.closed_task(id)) {
				Some(Ok(Some(task))) => Arc::new(task),
				Some(Err(error)) => return self.tell(Update::Failed(error.into())),
				Some(Ok(None)) | None => return,
			},
		};
		let projects = &mut self.data.world.projects;
		let Some(project) = projects.iter_mut().find(|known| known.id == task.project) else {
			return;
		};
		Arc::make_mut(project).tasks.push(task);
		self.forget_kept(id);
		self.tell_world();
		self.refresh_page();
		self.follow_pull(id);
	}

	/// Tells the board if someone watches it and it is not what they were last told.
	pub(crate) fn tell_board(&mut self) {
		if !self.board.watched {
			return;
		}
		let board = self.board_now();
		if self.board.told.as_deref() != Some(&board) {
			let board = Arc::new(board);
			self.board.told = Some(board.clone());
			self.tell(Update::Board(board));
		}
	}

	fn board_now(&mut self) -> Board {
		let data = &self.data;
		let wait: HashMap<TaskId, Vec<Reason>> = (data.reviews.iter())
			.filter_map(|(task, review)| {
				let plan = review.plan.as_ref()?;
				let waits = matches!(plan.state, PlanState::Waiting | PlanState::Later);
				waits.then(|| (*task, self.why_plan(*task, plan)))
			})
			.collect();
		let read = &mut self.board.read;
		let mut cards = HashMap::new();
		for task in data.world.tasks() {
			if let Some((state, card)) = data.board.cards.get(&task.id)
				&& *state == task.state
			{
				cards.insert(task.id, card.clone());
				continue;
			}
			let Some(conversation) = data.conversations.get(&task.id) else {
				continue;
			};
			let changes = data.changes.get(&task.id);
			let plan = wait.get(&task.id);
			let working = matches!(task.state, TaskState::Working { .. });
			let known = read.get(&task.id).is_some_and(|read| {
				Arc::ptr_eq(&read.conversation, conversation)
					&& read.changes.as_ref().map(Arc::as_ptr) == changes.map(Arc::as_ptr)
					&& read.card.plan.as_ref() == plan
					&& read.working == working
			});
			if !known {
				let card = Card {
					plan: plan.cloned(),
					..card_of(conversation, changes.map(|it| &**it), working)
				};
				let card = Arc::new(card);
				read.insert(
					task.id,
					Read {
						conversation: conversation.clone(),
						changes: changes.cloned(),
						working,
						card,
					},
				);
			}
			cards.insert(task.id, read[&task.id].card.clone());
		}
		// A card that was given as it is stays as it is.
		let read = cards
			.iter_mut()
			.filter(|(task, _)| !data.board.cards.contains_key(task));
		for (task, card) in read {
			self.mark_pull(*task, card);
		}
		let mut side = data.board.side.clone();
		side.tasks.retain(|task| data.world.task(*task).is_some());
		let closed = data.board.closed.iter();
		let bot_tasks = data.board.bot_tasks.iter();
		let mut board = Board {
			cards,
			closed: closed
				.filter(|closed| data.world.project(closed.task.project).is_some())
				.cloned()
				.collect(),
			bot_tasks: bot_tasks
				.filter(|task| data.world.bot(task.bot).is_some())
				.cloned()
				.collect(),
			side,
		};
		// The sample's are given as they are.
		if data.board.bot_tasks.is_empty() {
			board.bot_tasks = self.jobs_of_bots();
		}
		for closed in &mut board.closed {
			self.mark_pull(closed.task.id, &mut closed.card);
		}
		board
	}

	/// What the card says of its pull request.
	fn mark_pull(&self, task: TaskId, card: &mut Arc<Card>) {
		let merged = card.merged || self.is_merged(task);
		let waits = self
			.data
			.world
			.task(task)
			.is_some_and(|task| matches!(task.state, TaskState::Waiting(Need::Review { .. })));
		let can_open = card.can_open || (waits && card.changed.is_some() && !self.has_pull(task));
		if (merged, can_open) != (card.merged, card.can_open) {
			let card = Arc::make_mut(card);
			card.merged = merged;
			card.can_open = can_open;
		}
	}
}

fn card_of(conversation: &Conversation, changes: Option<&Changes>, working: bool) -> Card {
	let mut card = Card {
		question: conversation.open_question().map(|question| Asked {
			id: question.id,
			options: question.options.clone(),
			text: question.text.clone(),
		}),
		..Card::default()
	};
	if let Some(ready) = conversation.ready {
		card.unchecked = Some(ready.unchecked);
		card.changed = Some(Changed {
			added: ready.added,
			removed: ready.removed,
			files: Some(ready.files),
		});
	} else if let Some(changes) = changes.filter(|changes| !changes.files.is_empty()) {
		card.changed = Some(Changed {
			added: changes.files.iter().map(|file| file.added).sum(),
			removed: changes.files.iter().map(|file| file.removed).sum(),
			files: Some(changes.files.len()),
		});
	}
	let mut plan_seen = false;
	let mut tests_seen = false;
	for entry in conversation.entries.iter().rev() {
		let Entry::Work(work) = &**entry else {
			continue;
		};
		for step in work.steps.iter().rev() {
			match step {
				Step::Plan { steps } if working && !plan_seen => {
					plan_seen = true;
					let done = steps.iter().filter(|step| step.done).count();
					card.progress = Some((done, steps.len()));
				}
				Step::Tests { passed, failed, .. } if !tests_seen => {
					tests_seen = true;
					card.tests = (*failed == 0).then_some(*passed);
				}
				_ => {}
			}
		}
	}
	card
}

fn kept(db: &rusqlite::Connection) -> rusqlite::Result<(Vec<ClosedTask>, SideBySide)> {
	use rusqlite::{OptionalExtension, types::Type};
	use std::time::{Duration, UNIX_EPOCH};

	let json = |row: &rusqlite::Row, column: usize| -> rusqlite::Result<String> { row.get(column) };
	let bad = |column, error| {
		rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
	};
	let time = |stamp: i64| UNIX_EPOCH + Duration::from_nanos(stamp.max(0) as u64);
	let closed = db
		.prepare(
			"SELECT id, project, title, agent, state, changed_at, branch, closed_at, card FROM tasks
			LEFT JOIN closed_cards ON closed_cards.task = tasks.id
			WHERE closed_at IS NOT NULL ORDER BY closed_at DESC LIMIT ?1",
		)?
		.query_map([CLOSED_SHOWN as i64], |row| {
			Ok(ClosedTask {
				task: Arc::new(Task {
					id: TaskId(row.get(0)?),
					project: ProjectId(row.get(1)?),
					title: row.get(2)?,
					agent: serde_json::from_str(&json(row, 3)?).map_err(|error| bad(3, error))?,
					state: serde_json::from_str(&json(row, 4)?).map_err(|error| bad(4, error))?,
					changed_at: time(row.get(5)?),
					branch: row.get(6)?,
				}),
				at: time(row.get(7)?),
				// A card this version can't read says nothing.
				card: row
					.get::<_, Option<String>>(8)?
					.and_then(|card| serde_json::from_str(&card).ok())
					.unwrap_or_default(),
			})
		})?
		.collect::<Result<_, _>>()?;
	let side: Option<String> = db
		.query_row("SELECT value FROM side_by_side", [], |row| row.get(0))
		.optional()?;
	// A value this version can't read is the same as none.
	let side = side.and_then(|value| serde_json::from_str(&value).ok());
	Ok((closed, side.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, UNIX_EPOCH};

	use super::*;
	use crate::{Agent, Command, Data, Engine, Look, Origin, Project};

	fn world(states: &[(i64, u64)]) -> World {
		let tasks = states.iter().map(|&(id, since)| {
			Arc::new(Task {
				id: TaskId(id),
				project: ProjectId(1),
				title: "a task".into(),
				agent: Agent::Claude,
				state: TaskState::Working {
					doing: String::new(),
				},
				changed_at: UNIX_EPOCH + Duration::from_secs(since),
				branch: None,
			})
		});
		World {
			projects: vec![Arc::new(Project {
				id: ProjectId(1),
				name: "p".into(),
				path: "/p".into(),
				look: Look::ALL[0],
				origin: Origin::Own,
				missing: false,
				git: false,
				tasks: tasks.collect(),
			})],
			..World::default()
		}
	}

	#[test]
	fn who_started_first_keeps_the_place() {
		let world = world(&[(1, 30), (2, 10), (3, 20)]);
		let places = places(&world, TasksAtOnce(2));
		assert_eq!(places.running, [TaskId(2), TaskId(3)]);
		assert_eq!(places.waiting, [TaskId(1)]);
		assert_eq!(super::places(&world, TasksAtOnce(0)).running, [TaskId(2)]);
	}

	#[test]
	fn a_closed_task_is_kept_and_can_come_back() {
		let (engine, updates) = Engine::start(Data {
			world: world(&[(1, 0), (2, 0)]),
			..Data::default()
		});
		let board = || loop {
			if let Ok(Update::Board(board)) = updates.recv_blocking() {
				return board;
			}
		};
		engine.send(Command::Board(BoardCommand::Watch));
		engine.send(Command::Board(BoardCommand::ShowBeside(TaskId(2))));
		assert_eq!(board().side.tasks, []);
		assert_eq!(board().side.tasks, [TaskId(2)]);
		engine.send(Command::CloseTask(TaskId(2)));
		let closed = board();
		assert_eq!(closed.closed[0].task.id, TaskId(2));
		assert_eq!(closed.side.tasks, []);
		engine.send(Command::Board(BoardCommand::Reopen(TaskId(2))));
		assert_eq!(board().closed, []);
	}
}
