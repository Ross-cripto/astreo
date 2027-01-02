//! What the window knows: the last the engine told, and where the person is.

use std::{
	collections::HashMap,
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime},
};

use astreo_engine::{
	AccountUse, Agent, Agents, Available, Bases, Board, BotId, Changes, Command, Computer,
	Conversation, Desk, Engine, Failure, GitError, Harnesses, Inbox, KeyCommand, Keys, Permissions,
	Place, Project, ProjectId, Pull, Review, Settings, Specialist, Task, TaskDraft, TaskId,
	TaskState, Update, Usage, Welcome, World, Writer, Written,
	bots::{BotCommand, Face, Helping, Inside, Memory, Talk},
	browse::{CodeCommand, CodeOf},
	link::{Connection, Folders, Invitation, Linking, There},
	project::{Period, Summary, TasksPage},
	release::Newer,
	terminal::Session,
	web::Web,
};
use gpui::{Context, EventEmitter, PathPromptOptions, TaskExt};

use crate::{
	backgrounds::Behind,
	far,
	known_code::KnownCode,
	paused::paused,
	reach::{AtReach, key_of_screen},
	text,
};

/// The one place the views read from. A view subscribes to it and redraws only for the
/// [`Changed`] that touches what it shows.
pub struct AppState {
	engine: Engine,
	/// The engine was asked to end.
	closing: bool,
	/// What was asked of the engine, for the tests of what is pressed.
	#[cfg(test)]
	pub(crate) sent: std::cell::RefCell<Vec<Command>>,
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
	bot_drafts: HashMap<BotId, String>,
	helper_started: bool,
	summaries: HashMap<(ProjectId, Period), Arc<Summary>>,
	tasks_pages: HashMap<ProjectId, Arc<TasksPage>>,
	desks: HashMap<TaskId, Arc<Desk>>,
	reviews: HashMap<TaskId, Arc<Review>>,
	code: HashMap<CodeOf, KnownCode>,
	webs: HashMap<TaskId, Arc<Web>>,
	pulls: HashMap<TaskId, Arc<Pull>>,
	terminals: HashMap<TaskId, Arc<[Session]>>,
	pub settings: Arc<Settings>,
	pub computer: Arc<Computer>,
	pub agents: Arc<Agents>,
	/// Empty until a screen asks for it.
	pub board: Arc<Board>,
	/// Who can write the code. Empty until someone asks.
	pub writers: Arc<Vec<Writer>>,
	/// What is known of the account of each agent.
	pub accounts: Arc<[AccountUse]>,
	usages: HashMap<Period, Arc<Usage>>,
	pub harnesses: Arc<Harnesses>,
	/// What interrupts the person now.
	pub inbox: Arc<Inbox>,
	harness_talks: HashMap<ProjectId, Arc<Conversation>>,
	/// What goes on in each of them.
	helping: HashMap<ProjectId, Helping>,
	/// Those of every project, without what they say.
	pub keys: Arc<Keys>,
	pub screen: Screen,
	/// What is over the screen, which waits dimmed.
	pub layer: Option<Layer>,
	/// The project the page of permissions is about. Nothing when it is about all.
	pub permissions_of: Option<ProjectId>,
	pub sidebar_open: bool,
	pub side: Side,
	/// The last thing that did not work, until the person closes it.
	pub failure: Option<Failure>,
	/// The task just closed, while it can be brought back.
	pub closed: Option<Arc<Task>>,
	/// What can be looked for or brought into a message.
	pub reach: AtReach,
	/// The project being taken out. It is not in `world` any more, and the engine does not know it
	/// until it can't be brought back.
	pub removed: Option<Arc<Project>>,
	/// The world as the engine told it, with `removed`.
	told: Arc<World>,
	ready: bool,
	/// Where a task starts when the person goes home.
	home_project: Option<ProjectId>,
	/// What is being written for each project, which is not a task yet.
	drafts: HashMap<ProjectId, Written>,
	task_drafts: Vec<(TaskId, TaskDraft)>,
	bases: HashMap<ProjectId, Result<Bases, GitError>>,
	/// The agents of this computer, once the engine has looked.
	pub available: Option<Arc<[Available]>>,
	/// A newer version that runs the next time Astreo starts.
	pub release: Option<Arc<str>>,
	/// A newer version that is not in place yet.
	pub newer: Option<Newer>,
	/// What the times on screen count from. It moves on its own.
	pub now: SystemTime,
	/// The picture behind the window.
	pub behind: Behind,
	/// How adding another computer goes, while somebody waits for it.
	pub linking: Option<Arc<Linking>>,
	/// The computer that has the projects, when it is not this window's own engine.
	pub there: Option<Arc<There>>,
	/// Since when it is not there.
	silent_since: Option<SystemTime>,
	/// The task whose pull request the person asked to open from somewhere else, until its button
	/// has the keyboard.
	pub to_send: Option<TaskId>,
	/// The address that Astreo was opened with, for the person to say yes or no.
	pub invitation: Option<Invitation>,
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
	/// Using the projects of another computer.
	Join,
	/// Whether the agents of this computer go to the one that is used.
	TakeAgents,
	/// A folder of the computer that is used: where that project is now, or one to add.
	Folders(Option<ProjectId>),
	/// The terminals of a project, when no task is in sight.
	ProjectTerminal(ProjectId),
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
	Review(TaskId),
	/// Some code that someone looks at, or its history.
	Code(CodeOf),
	/// The web of a task goes on or off, or its page is another.
	Web(TaskId),
	/// Its pull request is not as it was.
	Pull(TaskId),
	/// It has one more or one less, or one of them is not as it was.
	Terminals(TaskId),
	Settings,
	/// What is in this computer, or how much of it is in use.
	Computer,
	Agents,
	Board,
	Writers,
	/// The guardrails of some project, or the conversation where they are made.
	Harness,
	/// What has been spent, or how an account is.
	Usage,
	/// The keys of some project, or what a task asks for.
	Keys,
	/// There is a newer version, or it is already in place.
	Release,
	/// The person went somewhere else.
	Screen,
	/// Something was put over the screen, or taken away.
	Layer,
	/// Something did not work, or the person has read it.
	Failure,
	/// There is more to look for, or something asked for has arrived.
	Reach,
	/// The sidebar was shown or hidden, or lists something else.
	Layout,
	/// The times on screen are old.
	Time,
	/// Something about where a task starts: its project, what is being written, the branches or the
	/// agents there are. Or what was being written in the tasks has arrived.
	Start,
	/// What is behind the window, or the small gallery to choose it.
	Background,
	/// What interrupts the person.
	Inbox,
	/// How adding another computer goes.
	Linking,
	/// The computer that is used answers or not.
	There,
	/// Astreo was opened with the address of another computer.
	Invitation,
}

impl EventEmitter<Changed> for AppState {}

impl ProjectPage {
	/// What opens with a click on a project: where its first task starts, while it has none.
	pub fn first_of(project: &Project) -> Self {
		if project.tasks.is_empty() {
			Self::Tasks
		} else {
			Self::default()
		}
	}
}

fn is_in(world: &World, screen: Screen) -> bool {
	match screen {
		Screen::Task(task) => world.task(task).is_some(),
		Screen::Project(project, _) => world.project(project).is_some(),
		Screen::Bot(bot) => world.bot(bot).is_some(),
		_ => true,
	}
}

const TIME_MOVES: Duration = Duration::from_secs(20);
const UNDO_LASTS: Duration = Duration::from_secs(8);
/// What a connection that comes back by itself may take without anybody being told.
const SILENCE: Duration = Duration::from_secs(2);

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
		far::files_in(None, cx);
		// Nothing that runs in a task is left behind.
		cx.on_app_quit(|state, _| state.engine.close()).detach();
		Self {
			engine,
			closing: false,
			#[cfg(test)]
			sent: Default::default(),
			world: Arc::default(),
			conversations: HashMap::new(),
			changes: HashMap::new(),
			insides: HashMap::new(),
			talks: HashMap::new(),
			memory: Arc::default(),
			expected_bot: None,
			bot_drafts: HashMap::new(),
			helper_started: false,
			summaries: HashMap::new(),
			tasks_pages: HashMap::new(),
			desks: HashMap::new(),
			reviews: HashMap::new(),
			code: HashMap::new(),
			webs: HashMap::new(),
			pulls: HashMap::new(),
			terminals: HashMap::new(),
			settings: Arc::default(),
			computer: Arc::default(),
			agents: Arc::default(),
			board: Arc::default(),
			writers: Arc::default(),
			accounts: Arc::default(),
			usages: HashMap::new(),
			harnesses: Arc::default(),
			inbox: Arc::default(),
			harness_talks: HashMap::new(),
			helping: HashMap::new(),
			keys: Arc::default(),
			screen: Screen::default(),
			layer: None,
			permissions_of: None,
			sidebar_open: true,
			side: Side::default(),
			failure: None,
			closed: None,
			reach: AtReach::default(),
			removed: None,
			told: Arc::default(),
			ready: false,
			home_project: None,
			drafts: HashMap::new(),
			task_drafts: Vec::new(),
			bases: HashMap::new(),
			available: None,
			release: None,
			newer: None,
			now: SystemTime::now(),
			behind: Behind::default(),
			linking: None,
			there: None,
			silent_since: None,
			to_send: None,
			invitation: None,
		}
	}

	pub(crate) fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
		match update {
			Update::World(world) => {
				self.told = world;
				self.ready = true;
				self.show_world(cx);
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
				self.learn_models(task, &desk, cx);
				self.desks.insert(task, desk);
				cx.emit(Changed::Desk(task));
			}
			Update::Review(task, review) => {
				self.reviews.insert(task, review);
				cx.emit(Changed::Review(task));
			}
			Update::Code(of, update) => {
				self.code.entry(of).or_default().apply(update);
				cx.emit(Changed::Code(of));
			}
			Update::Web(task, web) => {
				self.webs.insert(task, web);
				cx.emit(Changed::Web(task));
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
				// A window of a computer whose engine runs without one. In a device nobody is new.
				let is_here = self.there.as_ref().is_some_and(|there| there.here);
				if is_here && !self.ready && self.exists(Screen::Welcome) {
					self.open(Screen::Welcome, cx);
				}
			}
			Update::Computer(computer) => {
				self.computer = computer;
				cx.emit(Changed::Computer);
			}
			Update::Place(place) => {
				let screen = screen_of(place);
				// The person may already be somewhere by the time it arrives.
				if self.screen == Screen::default() && self.exists(screen) {
					if matches!(screen, Screen::Today | Screen::Bot(_)) {
						self.show_side(Side::Bots, cx);
					}
					self.open(screen, cx);
				}
			}
			Update::Agents(agents) => {
				self.agents = agents;
				cx.emit(Changed::Agents);
			}
			Update::Board(board) => {
				self.board = board;
				cx.emit(Changed::Board);
			}
			Update::Reached(reached) => self.apply_reached(reached, cx),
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
			Update::Helping(project, now) => {
				self.helping.insert(project, now);
				cx.emit(Changed::Harness);
			}
			Update::Inbox(inbox) => {
				self.inbox = inbox;
				cx.emit(Changed::Inbox);
			}
			Update::Usage(usage) => {
				self.usages.insert(usage.period, usage);
				cx.emit(Changed::Usage);
			}
			Update::Accounts(accounts) => {
				self.accounts = accounts;
				cx.emit(Changed::Usage);
			}
			Update::Keys(keys) => {
				self.keys = keys;
				cx.emit(Changed::Keys);
			}
			Update::Release(version) => {
				self.release = Some(version);
				self.newer = None;
				cx.emit(Changed::Release);
			}
			Update::Newer(newer) => {
				self.newer = Some(newer);
				cx.emit(Changed::Release);
			}
			Update::Failed(failure) => {
				self.behind.hear_failure();
				self.failure = Some(failure);
				cx.emit(Changed::Failure);
			}
			Update::Added(project) => self.show_added(project, cx),
			Update::Started(task) => self.open(Screen::Task(task), cx),
			Update::Drafts(drafts) => {
				for (project, text) in drafts {
					self.drafts.entry(project).or_insert(text);
				}
				cx.emit(Changed::Start);
			}
			Update::TaskDrafts(drafts) => {
				for (task, draft) in drafts {
					if !self.task_drafts(task).any(|known| known.is_like(&draft)) {
						self.task_drafts.push((task, draft));
					}
				}
				cx.emit(Changed::Start);
			}
			Update::Bases(project, bases) => {
				self.bases.insert(project, bases);
				cx.emit(Changed::Start);
			}
			// How it goes is a piece of the conversation where the person asked for it, which the engine
			// keeps: it comes with `Update::Talk`.
			Update::Adding(_) => {}
			Update::Available(agents) => {
				self.available = Some(agents);
				cx.emit(Changed::Start);
			}
			Update::Linking(linking) => {
				self.linking = linking;
				cx.emit(Changed::Linking);
			}
			Update::There(there) => self.hear_there(there, cx),
		}
	}

	fn hear_there(&mut self, there: Arc<There>, cx: &mut Context<Self>) {
		let was_silent = self.silence().is_some();
		if there.connection == Connection::On {
			if self.silent_since.take().is_some() {
				self.behind.hear_back();
				far::ask_again(cx);
			}
		} else if self.silent_since.is_none() {
			self.silent_since = Some(SystemTime::now());
			cx.spawn(async move |state, cx| {
				cx.background_executor().timer(SILENCE).await;
				let told = state.update(cx, |state, cx| {
					state.show_world(cx);
					cx.emit(Changed::There);
				});
				told.ok();
			})
			.detach();
		}
		if self.there.is_none() && !there.here {
			far::files_in(Some(self.engine.clone()), cx);
		}
		self.there = Some(there);
		if was_silent != self.silence().is_some() {
			self.show_world(cx);
		}
		cx.emit(Changed::There);
	}

	/// Whether the projects are in another computer, whose files and screen are not at hand.
	pub fn is_device(&self) -> bool {
		self.there.as_ref().is_some_and(|there| !there.here)
	}

	/// Whether the computer that has the projects can be asked for something now.
	pub fn is_there(&self) -> bool {
		self.silent_since.is_none()
	}

	/// The computer that is used and can't be worked with now, and since when.
	pub fn silence(&self) -> Option<(&There, SystemTime)> {
		let (there, since) = (self.there.as_deref()?, self.silent_since?);
		let lasts = since.elapsed().unwrap_or_default() >= SILENCE;
		(there.connection != Connection::Away || lasts).then_some((there, since))
	}

	/// Asks the person whether to use the computer of that address.
	pub fn invite(&mut self, invitation: Invitation, cx: &mut Context<Self>) {
		self.invitation = Some(invitation);
		cx.emit(Changed::Invitation);
		self.show_layer(Some(Layer::Join), cx);
	}

	/// The folders of the computer that is used, in its home unless it is somewhere else.
	pub fn far_folders(
		&self,
		at: Option<PathBuf>,
	) -> impl Future<Output = Option<Folders>> + use<> {
		self.engine.far_folders(at)
	}

	/// Whether an agent is at work in this computer.
	pub fn works_here(&self) -> bool {
		let mut tasks = self.world.projects.iter().flat_map(|it| &it.tasks);
		!self.is_device() && tasks.any(|it| matches!(it.state, TaskState::Working { .. }))
	}

	/// Ends the engine, and waits until all is saved.
	pub fn close(&self) -> impl Future<Output = ()> + use<> {
		self.engine.close()
	}

	/// Only an agent at work says which models it has. The next task can choose among them.
	fn learn_models(&mut self, task: TaskId, desk: &Desk, cx: &mut Context<Self>) {
		let agent = self.world.task(task).map(|task| task.agent);
		let Some(available) = self.available.as_mut() else {
			return;
		};
		let learns = |known: &Available| {
			Some(known.agent) == agent && !desk.models.is_empty() && known.models != desk.models
		};
		if let Some(at) = available.iter().position(learns) {
			Arc::make_mut(available)[at].models = desk.models.clone();
			cx.emit(Changed::Start);
		}
	}

	/// The last world told, without the project that is being taken out.
	fn show_world(&mut self, cx: &mut Context<Self>) {
		self.world = match &self.removed {
			Some(removed) if self.told.project(removed.id).is_some() => {
				let mut world = (*self.told).clone();
				world.projects.retain(|project| project.id != removed.id);
				Arc::new(world)
			}
			_ => self.told.clone(),
		};
		if self.silence().is_some() {
			self.world = Arc::new(paused(&self.world));
		}
		if !self.exists(self.screen) {
			self.open(Screen::Home, cx);
		}
		self.open_awaited(cx);
		cx.emit(Changed::World);
	}

	/// For the drawing, where there is no other computer: one that stopped answering then.
	#[cfg(feature = "sample")]
	pub fn draw_lost(&mut self, name: &str, since: SystemTime, cx: &mut Context<Self>) {
		self.there = Some(Arc::new(There {
			name: name.into(),
			connection: Connection::Away,
			here: false,
		}));
		self.silent_since = Some(since);
		self.show_world(cx);
		cx.emit(Changed::There);
	}

	/// Goes to a folder that was just added, or to the project it already was.
	fn show_added(&mut self, id: ProjectId, cx: &mut Context<Self>) {
		// It was being taken out, and the person changed their mind.
		if self.removed.take_if(|removed| removed.id == id).is_some() {
			self.show_world(cx);
		}
		let Some(project) = self.world.project(id) else {
			return;
		};
		match self.screen {
			// It says by itself what comes after.
			Screen::Welcome => {}
			Screen::Home if self.world.projects.len() > 1 => self.start_in(id, cx),
			_ => {
				let page = ProjectPage::first_of(project);
				self.open(Screen::Project(id, page), cx);
			}
		}
	}

	/// Whether the engine has told what there is. Before, an empty world means nothing.
	pub fn is_ready(&self) -> bool {
		self.ready
	}

	/// Whether what a screen is about is still there.
	pub(crate) fn exists(&self, screen: Screen) -> bool {
		if screen == Screen::Welcome {
			return self.settings.welcome != Welcome::Done;
		}
		is_in(&self.world, screen)
	}

	/// Whether it is there or can still be brought back.
	pub(crate) fn may_come_back(&self, screen: Screen) -> bool {
		is_in(&self.told, screen)
			|| self
				.closed
				.as_ref()
				.is_some_and(|task| screen == Screen::Task(task.id))
	}

	pub fn send(&self, command: Command) {
		#[cfg(test)]
		self.sent.borrow_mut().push(command.clone());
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
		self.bot_drafts.retain(|bot, _| world.bot(*bot).is_some());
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
			self.send_bots(BotCommand::Mornings(text::bots::mornings(cx)));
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
				self.bot_drafts.insert(bot, draft);
			}
			self.show_side(Side::Bots, cx);
			self.open(Screen::Bot(bot), cx);
		}
	}

	pub fn take_draft(&mut self, bot: BotId) -> Option<String> {
		self.bot_drafts.remove(&bot)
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

	/// None until the engine has read it once.
	pub fn usage(&self, period: Period) -> Option<Arc<Usage>> {
		self.usages.get(&period).cloned()
	}

	/// No task of this agent works until its account renews.
	pub fn is_stopped(&self, agent: Agent) -> bool {
		let account = self.accounts.iter().find(|known| known.agent == agent);
		account.is_some_and(|account| account.stopped)
	}

	pub fn tasks_page(&self, project: ProjectId) -> Arc<TasksPage> {
		self.tasks_pages.get(&project).cloned().unwrap_or_default()
	}

	pub fn review(&self, task: TaskId) -> Arc<Review> {
		self.reviews.get(&task).cloned().unwrap_or_default()
	}

	/// The last that was told of some code, if anything was.
	pub fn code(&self, of: CodeOf) -> Option<&KnownCode> {
		self.code.get(&of)
	}

	pub fn web(&self, task: TaskId) -> Arc<Web> {
		self.webs.get(&task).cloned().unwrap_or_default()
	}

	/// Nobody looks at some code any more.
	pub fn close_code(&mut self, of: CodeOf) {
		self.code.remove(&of);
		self.send(Command::Code(of, CodeCommand::Close));
	}

	/// The bot that is there from the start.
	pub fn helper(&self) -> Option<BotId> {
		let mut bots = self.world.bots.iter().map(|bot| bot.id);
		bots.find(|bot| self.inside(*bot).helper)
	}

	/// Where the harness of a project is made by talking with the helper.
	pub fn harness_talk(&self, project: ProjectId) -> Arc<Conversation> {
		self.harness_talks
			.get(&project)
			.cloned()
			.unwrap_or_default()
	}

	pub fn helping(&self, project: ProjectId) -> Helping {
		self.helping.get(&project).cloned().unwrap_or_default()
	}

	/// Nothing until the engine has looked at what the task changed.
	pub fn known_changes(&self, task: TaskId) -> Option<&Arc<Changes>> {
		self.changes.get(&task)
	}

	pub fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		self.to_send.take_if(|task| screen != Screen::Task(*task));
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
		if screen == Screen::Home
			&& let Some(project) = self.project_on_screen()
		{
			self.home_project = Some(project);
		}
		if let Some(place) = place_of(screen) {
			self.send(Command::RememberPlace(place));
		}
		if screen == Screen::Backgrounds {
			self.behind.came_from = self.screen;
		}
		self.show_background_menu(false, cx);
		self.screen = screen;
		self.used(key_of_screen(screen));
		cx.emit(Changed::Screen);
	}

	pub(crate) fn project_on_screen(&self) -> Option<ProjectId> {
		match self.screen {
			Screen::Task(task) => Some(self.world.task(task)?.project),
			Screen::Project(project, _) => Some(project),
			_ => None,
		}
	}

	/// Goes where a task starts, with that project chosen.
	pub fn start_in(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		self.open(Screen::Home, cx);
		self.home_project = Some(project);
		cx.emit(Changed::Start);
	}

	/// The project a task starts in: the one the person chose or came from, or else the one where
	/// something happened last.
	pub fn home_project(&self) -> Option<&Arc<Project>> {
		let last = |project: &Arc<Project>| project.tasks.iter().map(|task| task.changed_at).max();
		self.home_project
			.and_then(|id| self.world.project(id))
			.or_else(|| {
				// The first one wins when nothing has happened in any.
				self.world.projects.iter().rev().max_by_key(|p| last(p))
			})
	}

	pub fn draft(&self, project: ProjectId) -> Written {
		self.drafts.get(&project).cloned().unwrap_or_default()
	}

	/// Keeps what is being written for a project, also when the app closes.
	pub fn set_draft(&mut self, project: ProjectId, text: Written) {
		if self.draft(project) == text {
			return;
		}
		if text.is_empty() {
			self.drafts.remove(&project);
		} else {
			self.drafts.insert(project, text.clone());
		}
		self.send(Command::SetDraft { project, text });
	}

	/// What is being written in a task and was not sent.
	pub fn task_drafts(&self, task: TaskId) -> impl Iterator<Item = &TaskDraft> {
		let drafts = self.task_drafts.iter();
		drafts.filter_map(move |(of, draft)| (*of == task).then_some(draft))
	}

	/// Keeps what is being written in a task, also when the app closes.
	pub fn set_task_draft(&mut self, task: TaskId, draft: TaskDraft) {
		let known = self.task_drafts(task).find(|known| known.is_like(&draft));
		if known.map_or(draft.is_empty(), |known| *known == draft) {
			return;
		}
		self.task_drafts
			.retain(|(of, known)| *of != task || !known.is_like(&draft));
		if !draft.is_empty() {
			self.task_drafts.push((task, draft.clone()));
		}
		self.send(Command::SetTaskDraft(task, draft));
	}

	/// The branches a task of a project can start from, once the engine has looked.
	pub fn bases(&self, project: ProjectId) -> Option<&Result<Bases, GitError>> {
		self.bases.get(&project)
	}

	/// Puts something over the screen, or takes away what there is.
	pub fn show_layer(&mut self, layer: Option<Layer>, cx: &mut Context<Self>) {
		if self.layer != layer {
			if layer != Some(Layer::Settings(SettingsPage::Permissions)) {
				self.permissions_of = None;
			}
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

	/// Adds a project by talking with the bot that does it. Without one, by choosing its folder.
	pub fn add_project(&mut self, cx: &mut Context<Self>) {
		if !self.ask_about_project(text::adding::which(cx), cx) {
			self.choose_project(cx);
		}
	}

	/// Takes the person where a project that does not exist yet begins, which is also by talking.
	pub fn begin_project(&mut self, cx: &mut Context<Self>) {
		self.ask_about_project(text::adding::what(cx), cx);
	}

	/// Whether there is someone to ask it.
	fn ask_about_project(&mut self, question: &str, cx: &mut Context<Self>) -> bool {
		let Some(bot) = self.helper() else {
			return false;
		};
		let hello = question.into();
		self.send_bots(BotCommand::NewProject { bot, hello });
		self.open(Screen::Bot(bot), cx);
		true
	}

	/// Takes the person where an agent for one job is made by talking, or changed when it is one of those.
	pub fn make_agent(&mut self, changes: Option<&Specialist>, cx: &mut Context<Self>) {
		let Some(bot) = self.helper() else {
			return;
		};
		let hello = match changes {
			Some(agent) => text::agents::what_to_change(&text::agents::name_of(agent, cx), cx),
			None => text::agents::what_for(cx).into(),
		};
		self.send_bots(BotCommand::NewAgent {
			bot,
			changes: changes.map(|agent| agent.id),
			hello,
		});
		self.open(Screen::Bot(bot), cx);
	}

	/// Lets the person choose a folder of their computer to work in.
	pub fn choose_project(&mut self, cx: &mut Context<Self>) {
		if self.is_device() {
			return self.show_layer(Some(Layer::Folders(None)), cx);
		}
		Self::choose_folder(|path| Command::AddProject { path }, cx);
	}

	/// Adds the folders among `paths`, which were dropped on the window. Other files are for
	/// whoever they are dropped on.
	pub fn add_dropped(&self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
		// They are of this computer, and the projects are in the other.
		if self.is_device() {
			return;
		}
		// A disk that does not answer would stop the window.
		let folders = cx.background_executor().spawn(async move {
			paths
				.into_iter()
				.filter(|path| path.is_dir())
				.collect::<Vec<_>>()
		});
		cx.spawn(async move |state, cx| {
			let folders = folders.await;
			state.update(cx, |state, _| state.send(Command::AddProjects(folders)))
		})
		.detach_and_log_err(cx);
	}

	/// Lets the person say where the folder of a project is now.
	pub fn find_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		if self.is_device() {
			return self.show_layer(Some(Layer::Folders(Some(project))), cx);
		}
		Self::choose_folder(move |path| Command::PointProject { project, path }, cx);
	}

	fn choose_folder(then: impl Fn(PathBuf) -> Command + 'static, cx: &mut Context<Self>) {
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
					state.send(then(path));
				}
			})
		})
		.detach_and_log_err(cx);
	}

	pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
		let was = self.settings.clone();
		let mut to = (*was).clone();
		change(&mut to);
		self.send(Command::ChangeSettings { was, to });
	}

	/// What the agents have to ask: in one project, or in all.
	pub fn permissions(&self, project: Option<ProjectId>) -> Permissions {
		let all = &self.settings.permissions;
		project.map_or_else(
			|| all.clone(),
			|project| self.harnesses.permissions_in(project, all),
		)
	}

	pub fn change_permissions(
		&self,
		project: Option<ProjectId>,
		change: impl FnOnce(&mut Permissions),
	) {
		let Some(project) = project else {
			return self.change_settings(|settings| change(&mut settings.permissions));
		};
		let was = self.permissions(Some(project));
		let mut to = was.clone();
		change(&mut to);
		self.send(Command::ChangePermissions { project, was, to });
	}

	/// Opens what the agents have to ask in one project.
	pub fn open_permissions(&mut self, project: ProjectId, cx: &mut Context<Self>) {
		self.permissions_of = Some(project);
		self.show_layer(Some(Layer::Settings(SettingsPage::Permissions)), cx);
	}

	/// Goes from what one project has of its own to what holds in all.
	pub fn leave_project_permissions(&mut self, cx: &mut Context<Self>) {
		if self.permissions_of.take().is_some() {
			cx.emit(Changed::Settings);
		}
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
		// There is one thing to undo at a time.
		self.finish_removing(cx);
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

	/// Brings back what was just closed or taken out.
	pub fn undo_close(&mut self, cx: &mut Context<Self>) {
		let in_keys = self.layer == Some(Layer::Settings(SettingsPage::Secrets));
		if in_keys && self.keys.removed.is_some() {
			self.send(Command::Key(KeyCommand::UndoRemove));
		} else if self.closed.take().is_some() {
			self.send(Command::UndoClose);
			cx.emit(Changed::World);
		} else if self.removed.take().is_some() {
			self.show_world(cx);
		}
	}

	/// Takes a project out of the list, with a while to think twice: with it goes all that was said
	/// in its tasks. Its folder is not touched.
	pub fn remove_project(&mut self, id: ProjectId, cx: &mut Context<Self>) {
		let Some(project) = self.world.project(id).cloned() else {
			return;
		};
		self.finish_removing(cx);
		self.closed = None;
		self.removed = Some(project);
		self.show_world(cx);
		cx.spawn(async move |state, cx| {
			cx.background_executor().timer(UNDO_LASTS).await;
			state.update(cx, |state, cx| {
				if state.removed.as_ref().is_some_and(|last| last.id == id) {
					state.finish_removing(cx);
				}
			})
		})
		.detach_and_log_err(cx);
	}

	fn finish_removing(&mut self, cx: &mut Context<Self>) {
		if let Some(project) = self.removed.take() {
			self.send(Command::RemoveProject(project.id));
			self.drafts.remove(&project.id);
			// Until the engine says it, the world is still the one with it.
			let mut world = (*self.told).clone();
			world.projects.retain(|known| known.id != project.id);
			self.told = Arc::new(world);
			self.show_world(cx);
		}
	}

	pub fn set_now(&mut self, now: SystemTime, cx: &mut Context<Self>) {
		self.now = now;
		cx.emit(Changed::Time);
	}
}

/// The screen the engine keeps as the last place, if it is one to come back to.
fn place_of(screen: Screen) -> Option<Place> {
	Some(match screen {
		Screen::Home => Place::Home,
		Screen::Task(task) => Place::Task(task),
		Screen::Tasks => Place::Tasks,
		Screen::Board => Place::Board,
		Screen::Project(project, _) => Place::Project(project),
		Screen::Today => Place::Today,
		Screen::Agents => Place::Agents,
		Screen::Market(_) => Place::Market,
		Screen::Bot(bot) => Place::Bot(bot),
		Screen::Backgrounds | Screen::Welcome => return None,
	})
}

fn screen_of(place: Place) -> Screen {
	match place {
		Place::Home => Screen::Home,
		Place::Task(task) => Screen::Task(task),
		Place::Tasks => Screen::Tasks,
		Place::Board => Screen::Board,
		Place::Project(project) => Screen::Project(project, ProjectPage::default()),
		Place::Today => Screen::Today,
		Place::Agents => Screen::Agents,
		Place::Market => Screen::Market(MarketPage::default()),
		Place::Bot(bot) => Screen::Bot(bot),
	}
}
