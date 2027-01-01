//! What the window knows: the last the engine told, and where the person is.

use std::{
	collections::HashMap,
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	Agents, Board, BotId, Changes, Command, Conversation, Desk, Engine, Failure, Harnesses,
	ProjectId, Pull, Settings, Task, TaskId, Update, Welcome, World, Writer,
	bots::{BotCommand, Face, Inside, Memory, Talk},
	browse::{CodeCommand, CodeOf},
	project::{Period, Summary, TasksPage},
	terminal::Session,
};
use gpui::{Context, EventEmitter, PathPromptOptions, TaskExt};

use crate::{backgrounds::Behind, known_code::KnownCode, text};

/// The one place the views read from. A view subscribes to it and redraws only for the
/// [`Changed`] that touches what it shows.
pub struct AppState {
	engine: Engine,
	pub world: Arc<World>,
	conversations: HashMap<TaskId, Arc<Conversation>>,
	changes: HashMap<TaskId, Arc<Changes>>,
	insides: HashMap<BotId, Arc<Inside>>,
	talks: HashMap<BotId, Arc<Talk>>,
	/// What is remembered of the person, of each project and by each bot.
	pub memory: Arc<Memory>,
	/// A bot was asked for and is not there yet.
	expected_bot: Option<ExpectedBot>,
	/// What is waiting to be written in the field of a bot.
	drafts: HashMap<BotId, String>,
	helper_started: bool,
	summaries: HashMap<(ProjectId, Period), Arc<Summary>>,
	tasks_pages: HashMap<ProjectId, Arc<TasksPage>>,
	desks: HashMap<TaskId, Arc<Desk>>,
	code: HashMap<CodeOf, KnownCode>,
	pulls: HashMap<TaskId, Arc<Pull>>,
	terminals: HashMap<TaskId, Arc<[Session]>>,
	pub settings: Arc<Settings>,
	pub agents: Arc<Agents>,
	/// Empty until a screen asks for it.
	pub board: Arc<Board>,
	/// Who can write the code. Empty until someone asks.
	pub writers: Arc<Vec<Writer>>,
	pub harnesses: Arc<Harnesses>,
	harness_talks: HashMap<ProjectId, Arc<Conversation>>,
	pub screen: Screen,
	/// What is over the screen, which waits dimmed.
	pub layer: Option<Layer>,
	pub sidebar_open: bool,
	pub side: Side,
	/// The last thing that did not work, until the person closes it.
	pub failure: Option<Failure>,
	/// The task just closed, while it can be brought back.
	pub closed: Option<Arc<Task>>,
	/// A newer version that runs the next time Astreo starts.
	pub release: Option<Arc<str>>,
	/// What the times on screen count from. It moves on its own.
	pub now: SystemTime,
	/// The picture behind the window.
	pub behind: Behind,
}

struct ExpectedBot {
	after: BotId,
	draft: Option<String>,
}

/// What the main area shows. A new screen is a variant here, a file in `screens` and its arm in
/// [`screens::build`](crate::screens::build).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
	/// Where a task starts.
	#[default]
	Home,
	Task(TaskId),
	/// Several tasks side by side.
	Tasks,
	/// Every task of every project.
	Board,
	Project(ProjectId, ProjectPage),
	Today,
	Agents,
	Market(MarketPage),
	Bot(BotId),
	/// Every picture that can go behind the window.
	Backgrounds,
	/// The first time, which takes the whole window.
	Welcome,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProjectPage {
	#[default]
	Summary,
	Tasks,
	Code,
	Harness,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarketPage {
	#[default]
	Front,
	/// The agents this person already had in their computers.
	Yours,
}

/// What can be over the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
	Search,
	Settings(SettingsPage),
	About,
	/// The licenses of everything Astreo is built with.
	Notices,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPage {
	#[default]
	General,
	Look,
	Notices,
	Keys,
	Usage,
	Harness,
	Permissions,
	Limits,
	Memory,
	Secrets,
	Computer,
	Devices,
}

/// What the column at the left lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
	#[default]
	Projects,
	Bots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
	World,
	Conversation(TaskId),
	Changes(TaskId),
	/// What a bot is, may do and has for the person.
	Bot(BotId),
	/// What was said with a bot.
	Talk(BotId),
	Memory,
	/// How a project is going.
	Summary(ProjectId),
	/// What the list of tasks of a project shows besides the open ones.
	TasksPage(ProjectId),
	/// Its agent is not as it was.
	Desk(TaskId),
	/// Some code that someone looks at, or its history.
	Code(CodeOf),
	/// Its pull request is not as it was.
	Pull(TaskId),
	/// It has one more or one less, or one of them is not as it was.
	Terminals(TaskId),
	Settings,
	Agents,
	Board,
	Writers,
	/// The guardrails of some project, or the conversation where they are made.
	Harness,
	/// A newer version is in place.
	Release,
	/// The person went somewhere else.
	Screen,
	/// Something was put over the screen, or taken away.
	Layer,
	/// Something did not work, or the person has read it.
	Failure,
	/// The sidebar was shown or hidden, or lists something else.
	Layout,
	/// The times on screen are old.
	Time,
	/// What is behind the window, or the small gallery to choose it.
	Background,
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
		// Nothing that runs in a task is left behind.
		cx.on_app_quit(|state, _| state.engine.close()).detach();
		Self {
			engine,
			world: Arc::default(),
			conversations: HashMap::new(),
			changes: HashMap::new(),
			insides: HashMap::new(),
			talks: HashMap::new(),
			memory: Arc::default(),
			expected_bot: None,
			drafts: HashMap::new(),
			helper_started: false,
			summaries: HashMap::new(),
			tasks_pages: HashMap::new(),
			desks: HashMap::new(),
			code: HashMap::new(),
			pulls: HashMap::new(),
			terminals: HashMap::new(),
			settings: Arc::default(),
			agents: Arc::default(),
			board: Arc::default(),
			writers: Arc::default(),
			harnesses: Arc::default(),
			harness_talks: HashMap::new(),
			screen: Screen::default(),
			layer: None,
			sidebar_open: true,
			side: Side::default(),
			failure: None,
			closed: None,
			release: None,
			now: SystemTime::now(),
			behind: Behind::default(),
		}
	}

	pub(crate) fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
		match update {
			Update::World(world) => {
				self.world = world;
				if !self.exists(self.screen) {
					self.open(Screen::Home, cx);
				}
				cx.emit(Changed::World);
				self.keep_known_bots();
				self.open_expected_bot(cx);
				self.start_helper(cx);
			}
			Update::Conversation(task, conversation) => {
				self.conversations.insert(task, conversation);
				cx.emit(Changed::Conversation(task));
			}
			Update::Changes(task, changes) => {
				self.changes.insert(task, changes);
				cx.emit(Changed::Changes(task));
			}
			Update::Bot(bot, inside) => {
				self.insides.insert(bot, inside);
				cx.emit(Changed::Bot(bot));
			}
			Update::Talk(bot, talk) => {
				self.talks.insert(bot, talk);
				cx.emit(Changed::Talk(bot));
			}
			Update::Memory(memory) => {
				self.memory = memory;
				cx.emit(Changed::Memory);
			}
			Update::Summary(project, summary) => {
				self.summaries.insert((project, summary.period), summary);
				cx.emit(Changed::Summary(project));
			}
			Update::TasksPage(project, page) => {
				self.tasks_pages.insert(project, page);
				cx.emit(Changed::TasksPage(project));
			}
			Update::Desk(task, desk) => {
				self.desks.insert(task, desk);
				cx.emit(Changed::Desk(task));
			}

			Update::Code(of, update) => {
				self.code.entry(of).or_default().apply(update);
				cx.emit(Changed::Code(of));
			}
			Update::Pull(task, pull) => {
				self.pulls.insert(task, pull);
				cx.emit(Changed::Pull(task));
			}
			Update::Terminals(task, terminals) => {
				self.terminals.insert(task, terminals);
				cx.emit(Changed::Terminals(task));
			}
			Update::Settings(settings) => {
				self.behind.hear_settings(&self.settings, &settings);
				self.settings = settings;
				cx.emit(Changed::Settings);
			}
			Update::Agents(agents) => {
				self.agents = agents;
				cx.emit(Changed::Agents);
			}
			Update::Board(board) => {
				self.board = board;
				cx.emit(Changed::Board);
			}
			Update::Writers(writers) => {
				self.writers = writers;
				cx.emit(Changed::Writers);
			}
			Update::Harnesses(harnesses) => {
				self.harnesses = harnesses;
				cx.emit(Changed::Harness);
			}
			Update::HarnessTalk(project, talk) => {
				self.harness_talks.insert(project, talk);
				cx.emit(Changed::Harness);
			}
			Update::Release(version) => {
				self.release = Some(version);
				cx.emit(Changed::Release);
			}
			Update::Failed(failure) => {
				self.behind.hear_failure();
				self.failure = Some(failure);
				cx.emit(Changed::Failure);
			}
		}
	}

	/// Whether what a screen is about is still there.
	pub(crate) fn exists(&self, screen: Screen) -> bool {
		match screen {
			Screen::Task(task) => self.world.task(task).is_some(),
			Screen::Project(project, _) => self.world.project(project).is_some(),
			Screen::Bot(bot) => self.world.bots.iter().any(|known| known.id == bot),
			Screen::Welcome => self.settings.welcome != Welcome::Done,
			_ => true,
		}
	}

	pub fn send(&self, command: Command) {
		self.engine.send(command);
	}

	pub fn conversation(&self, task: TaskId) -> Arc<Conversation> {
		self.conversations.get(&task).cloned().unwrap_or_default()
	}

	pub fn desk(&self, task: TaskId) -> Arc<Desk> {
		self.desks.get(&task).cloned().unwrap_or_default()
	}

	pub fn pull(&self, task: TaskId) -> Arc<Pull> {
		self.pulls.get(&task).cloned().unwrap_or_default()
	}

	pub fn terminals(&self, task: TaskId) -> Arc<[Session]> {
		self.terminals.get(&task).cloned().unwrap_or_default()
	}

	pub fn changes(&self, task: TaskId) -> Arc<Changes> {
		self.changes.get(&task).cloned().unwrap_or_default()
	}

	pub fn inside(&self, bot: BotId) -> Arc<Inside> {
		self.insides.get(&bot).cloned().unwrap_or_default()
	}

	pub fn talk(&self, bot: BotId) -> Arc<Talk> {
		self.talks.get(&bot).cloned().unwrap_or_default()
	}

	pub fn send_bots(&self, command: BotCommand) {
		self.send(Command::Bot(command));
	}

	/// Makes a bot and goes to talk with it. `draft` is left written, for the person to send.
	pub fn make_bot(
		&mut self,
		name: String,
		hello: String,
		face: Option<Face>,
		draft: Option<String>,
	) {
		let last = self
			.world
			.bots
			.iter()
			.map(|bot| bot.id)
			.max_by_key(|id| id.0);
		self.expected_bot = Some(ExpectedBot {
			after: last.unwrap_or(BotId(0)),
			draft,
		});
		self.send_bots(BotCommand::Make { name, hello, face });
	}

	/// What was known of the bots that are gone goes with them.
	fn keep_known_bots(&mut self) {
		let world = &self.world;
		self.insides.retain(|bot, _| world.bot(*bot).is_some());
		self.talks.retain(|bot, _| world.bot(*bot).is_some());
		self.drafts.retain(|bot, _| world.bot(*bot).is_some());
	}

	/// The bot that is there from the start speaks the language of the person, so its words go from
	/// here. The engine makes it once in the life of the app.
	fn start_helper(&mut self, cx: &mut Context<Self>) {
		if !std::mem::replace(&mut self.helper_started, true) {
			self.send_bots(BotCommand::Helper {
				name: text::bots::helper_name(cx).into(),
				purpose: text::bots::helper_purpose(cx).into(),
				hello: text::bots::helper_hello(cx).into(),
			});
		}
	}

	fn open_expected_bot(&mut self, cx: &mut Context<Self>) {
		let Some(expected) = &self.expected_bot else {
			return;
		};
		let made = self.world.bots.iter().map(|bot| bot.id);
		if let Some(bot) = made
			.filter(|bot| bot.0 > expected.after.0)
			.max_by_key(|id| id.0)
		{
			if let Some(draft) = self.expected_bot.take().and_then(|expected| expected.draft) {
				self.drafts.insert(bot, draft);
			}
			self.show_side(Side::Bots, cx);
			self.open(Screen::Bot(bot), cx);
		}
	}

	pub fn take_draft(&mut self, bot: BotId) -> Option<String> {
		self.drafts.remove(&bot)
	}

	/// The engine with other data, for the drawings that don't start from the same.
	#[cfg(feature = "sample")]
	pub(crate) fn show(&mut self, data: astreo_engine::Data) {
		self.engine.show(data);
	}

	/// None until the engine has read it once.
	pub fn summary(&self, project: ProjectId, period: Period) -> Option<Arc<Summary>> {
		self.summaries.get(&(project, period)).cloned()
	}

	pub fn tasks_page(&self, project: ProjectId) -> Arc<TasksPage> {
		self.tasks_pages.get(&project).cloned().unwrap_or_default()
	}

	/// The last that was told of some code, if anything was.
	pub fn code(&self, of: CodeOf) -> Option<&KnownCode> {
		self.code.get(&of)
	}

	/// Nobody looks at some code any more.
	pub fn close_code(&mut self, of: CodeOf) {
		self.code.remove(&of);
		self.send(Command::Code(of, CodeCommand::Close));
	}

	/// Where the harness of a project is made by talking, once Ayudante has that conversation.
	pub fn harness_talk(&self, project: ProjectId) -> Option<Arc<Conversation>> {
		self.harness_talks.get(&project).cloned()
	}

	/// Nothing until the engine has looked at what the task changed.
	pub fn known_changes(&self, task: TaskId) -> Option<&Arc<Changes>> {
		self.changes.get(&task)
	}

	pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		if self.screen == screen {
			return;
		}
		if let Screen::Task(task) = screen {
			self.send(Command::OpenTask(task));
		}
		match screen {
			Screen::Bot(bot) => self.send_bots(BotCommand::Open(bot)),
			_ if matches!(self.screen, Screen::Bot(_)) => self.send_bots(BotCommand::Leave),
			_ => {}
		}
		if screen == Screen::Backgrounds {
			self.behind.came_from = self.screen;
		}
		self.show_background_menu(false, cx);
		self.screen = screen;
		cx.emit(Changed::Screen);
	}

	/// Puts something over the screen, or takes away what there is.
	pub fn show_layer(&mut self, layer: Option<Layer>, cx: &mut Context<Self>) {
		if self.layer != layer {
			self.layer = layer;
			cx.emit(Changed::Layer);
		}
	}

	pub fn show_side(&mut self, side: Side, cx: &mut Context<Self>) {
		if self.side != side {
			self.side = side;
			cx.emit(Changed::Layout);
		}
	}

	/// Lets the person choose a folder of their computer to work in.
	pub fn choose_project(&self, cx: &mut Context<Self>) {
		let chosen = cx.prompt_for_paths(PathPromptOptions {
			files: false,
			directories: true,
			multiple: false,
			prompt: None,
		});
		cx.spawn(async move |state, cx| {
			let Ok(Ok(Some(paths))) = chosen.await else {
				return Ok(());
			};
			state.update(cx, |state, _| {
				for path in paths {
					state.send(Command::AddProject { path });
				}
			})
		})
		.detach_and_log_err(cx);
	}

	pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
		let mut settings = (*self.settings).clone();
		change(&mut settings);
		self.send(Command::SetSettings(settings));
	}

	pub fn forget_failure(&mut self, cx: &mut Context<Self>) {
		self.failure = None;
		cx.emit(Changed::Failure);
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
