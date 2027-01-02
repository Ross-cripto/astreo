use std::{
	collections::HashMap,
	panic::{self, AssertUnwindSafe, catch_unwind},
	path::{Path, PathBuf},
	sync::Arc,
	thread,
	time::{Instant, SystemTime},
};

use async_channel::{Receiver, Sender, WeakSender};
use serde::{Deserialize, Serialize};

use crate::{
	Agent, AgentRequest, Agents, Available, Bases, Board, BoardCommand, BoardData, BotId, Changes,
	Computer, Conversation, Desk, DeviceId, Entry, Failure, GitError, Need, Place, ProjectId,
	QuestionId, Reach, Reached, Review, ReviewCommand, ReviewData, Service, Settings, Start,
	StoreError, Task, TaskDraft, TaskId, TaskState, World, Writer, Written,
	agent::Mode,
	agents::proof::Proofs,
	board::BoardState,
	bots::{self, BotCommand, Bots, Mind},
	browse::{Browsing, CodeCommand, CodeOf, CodeUpdate},
	clients::{Clients, Viewer},
	computer::Looks,
	desk::Places,
	harnesses::Harnesses,
	keys::{KeyCommand, KeyState, Keys},
	limits::{Area, GuardrailId, Proposal, Scope},
	link::{Folders, LinkCommand, Linking, Links, Listen, Once, Print, There},
	notices::{Inbox, NoticeCommand, Ringer},
	others::{Adding, Others, OthersCommand, Uploads},
	permissions::Permissions,
	project::{Closing, Pages, Period, Summary, TasksPage},
	pulls::{PullCommand, Pulls},
	reach::{self, AtHand, Beside, Dropped, ProjectFile},
	store::{Ids, Store},
	terminal::{Session, TerminalCommand},
	usage::{AccountUse, Accounts, Usage},
	web::{Web, WebCommand, Webs},
	welcome::Writers,
};

/// What the window asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
	/// Send what is inside a task, now and each time it changes.
	OpenTask(TaskId),
	/// Take a task out of the list.
	CloseTask(TaskId),
	RenameTask {
		task: TaskId,
		name: String,
	},
	/// Bring a task that was just closed back to its place.
	UndoClose(TaskId),
	/// Say something to the agent of a task, which starts if it is not at work.
	Say {
		task: TaskId,
		text: Written,
	},
	/// Stop what the agent is doing, or its start. What it did stays.
	Stop(TaskId),
	/// Go on after what was in the way: what [`Desk::halt`] says, or the trouble of the agent.
	Retry(TaskId),
	SetMode {
		task: TaskId,
		mode: Mode,
	},
	/// The id of one of [`Desk::models`].
	SetModel {
		task: TaskId,
		model: Arc<str>,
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
	/// Make a folder of the disk a project. [`Update::Added`] says which, also when it already was.
	AddProject {
		path: PathBuf,
	},
	/// The same with several, in this order.
	AddProjects(Vec<PathBuf>),
	/// Say where the folder of a project is now.
	PointProject {
		project: ProjectId,
		path: PathBuf,
	},
	/// Forget a project, which can come back for a while. Its folder is not touched.
	RemoveProject(ProjectId),
	/// Bring back the one that was just removed.
	UndoRemove(ProjectId),
	RenameProject {
		project: ProjectId,
		name: String,
	},
	/// Put a project at another place in the list, counting from 0.
	MoveProject {
		project: ProjectId,
		to: usize,
	},
	/// Start a task with its first message, whose first line is its title. [`Update::Started`] says
	/// which one it is.
	NewTask {
		project: ProjectId,
		text: Written,
		agent: Agent,
		/// The id of one of the agent's models, or the one it takes by itself.
		model: Option<Arc<str>>,
		base: Start,
	},
	/// Keep what the person is writing for a project, which is not a task yet.
	SetDraft {
		project: ProjectId,
		text: Written,
	},
	/// Keep what the person is writing in a task, in the place of the one of its kind.
	SetTaskDraft(TaskId, TaskDraft),
	/// Tell the branches a task of this project can start from.
	LookAtBases(ProjectId),
	/// Give a project what a copy needs: a repository and its first commit. Its tasks that waited
	/// for it start.
	BeginGit(ProjectId),
	/// Look for the agents of this computer.
	FindAgents,
	/// What the person does in the review of a task.
	Review(TaskId, ReviewCommand),
	/// Look again whether the projects' folders are there.
	CheckFolders,
	/// Only what is different between the two changes: `was` may be from before another change that
	/// is on its way.
	ChangeSettings {
		was: Arc<Settings>,
		to: Settings,
	},
	Bot(BotCommand),
	/// Find out who is signed in and what is installed.
	LookAtComputer,
	/// Measure how busy the computer is, once.
	MeasureComputer,
	MeasureCopies,
	/// Delete the copies of the tasks that were closed.
	DeleteClosedCopies,
	/// Open the browser for the person to sign in to a service.
	Connect(Service),
	StopConnecting,
	Disconnect(Service),
	StartWithComputer(bool),
	ForgetDevice(DeviceId),
	/// Where the person is, to open there the next time.
	RememberPlace(Place),
	/// Send how a project is going, and again when something of it changes.
	OpenSummary {
		project: ProjectId,
		period: Period,
	},
	/// Send the tasks of a project with their pull requests, and again when something of it changes.
	OpenTasks(ProjectId),
	/// Send what was spent in all, and again each time something else is.
	OpenUsage(Period),
	Agents(AgentRequest),
	Board(BoardCommand),
	/// Something to look for, or to bring into a message.
	Reach(Reach),
	Web(TaskId, WebCommand),
	/// Look for the agents that write code, and whether the person is signed in to them.
	FindWriters,
	/// Open an agent's own page to sign in, because the person asked for it.
	SignIn(Agent),
	StopSigningIn(Agent),
	/// Look at the code of a project or of a task.
	Code(CodeOf, CodeCommand),
	Pull(PullCommand),
	Others(OthersCommand),
	/// Try a guardrail and keep it, in place of another if it says which. When it lets more through
	/// than that one, or it is a program, it waits for the person's yes.
	KeepGuardrail {
		proposal: Proposal,
		scope: Scope,
		replaces: Option<GuardrailId>,
	},
	/// Take a guardrail out. It waits for the person's yes.
	RemoveGuardrail(GuardrailId),
	/// What the person says, in the window, to one of [`Harnesses::softer`], by its number.
	AnswerSofter {
		number: u64,
		yes: bool,
	},
	/// Leave out what can't be read of what holds there, so that it can be worked in again. What
	/// Astreo brings is as it brings it.
	RepairHarness(Scope),
	/// The person has seen the guardrails of a kind that hold in a project.
	SeeGuardrails {
		project: ProjectId,
		area: Area,
	},
	/// Change what the agents have to ask in one project. `was` is what held there when the person
	/// changed it into `to`, and only what is not the same in the two is taken.
	ChangePermissions {
		project: ProjectId,
		was: Permissions,
		to: Permissions,
	},
	/// Say something in the conversation where the harness of a project is made.
	SayOfHarness {
		project: ProjectId,
		text: Written,
	},
	/// Stop what is being answered there.
	StopOfHarness(ProjectId),
	/// Answer again what could not be answered there.
	RetryOfHarness(ProjectId),
	/// Keep looking for a newer Astreo and put it in place of this one. It is for the computer that
	/// asks for it.
	#[serde(skip)]
	WatchReleases(crate::release::Releases),
	/// Brings the newer version that [`Update::Newer`] told of.
	UpdateNow,
	/// Put a copy of this photo behind the window.
	TakePhoto(Dropped),
	Terminal(TaskId, TerminalCommand),
	Notice(NoticeCommand),
	Key(KeyCommand),
	/// Add another computer of the person to work from it with this one.
	Link(LinkCommand),
}

/// What the engine tells. Each brings all there is of its kind, so the last one is enough.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Update {
	World(Arc<World>),
	Conversation(TaskId, Arc<Conversation>),
	Changes(TaskId, Arc<Changes>),
	Desk(TaskId, Arc<Desk>),
	Review(TaskId, Arc<Review>),
	Settings(Arc<Settings>),
	Bot(BotId, Arc<bots::Inside>),
	Talk(BotId, Arc<bots::Talk>),
	Memory(Arc<bots::Memory>),
	Computer(Arc<Computer>),
	/// Where the person was the last time. It comes once, when they want to go back there.
	Place(Place),
	Agents(Arc<Agents>),
	Board(Arc<Board>),
	Reached(Reached),
	/// It has a page that is alive, which the link takes to another computer in its own way.
	#[serde(skip)]
	Web(TaskId, Arc<Web>),
	Writers(Arc<Vec<Writer>>),
	Code(CodeOf, CodeUpdate),
	Pull(TaskId, Arc<crate::Pull>),
	/// How a project of others is being added.
	Adding(Arc<Adding>),
	/// The terminals of a task, in order. What is on their screens comes straight from each one.
	#[serde(skip)]
	Terminals(TaskId, Arc<[Session]>),
	Failed(Failure),
	/// A folder is this project, new or not.
	Added(ProjectId),
	/// A task was made of what the person wrote.
	Started(TaskId),
	/// What was being written for each project when Astreo closed.
	Drafts(Vec<(ProjectId, Written)>),
	/// The same of each task.
	TaskDrafts(Vec<(TaskId, TaskDraft)>),
	Bases(ProjectId, Result<Bases, GitError>),
	Available(Arc<[Available]>),
	Summary(ProjectId, Arc<Summary>),
	TasksPage(ProjectId, Arc<TasksPage>),
	Usage(Arc<Usage>),
	/// The accounts whose agent has said how much of its plan is used.
	Accounts(Arc<[AccountUse]>),
	Harnesses(Arc<Harnesses>),
	/// The conversation where the harness of a project is made.
	HarnessTalk(ProjectId, Arc<Conversation>),
	/// What the one who answers there is doing.
	Helping(ProjectId, bots::Helping),
	/// A newer version is in place, and runs the next time Astreo starts.
	Release(Arc<str>),
	/// There is a newer version, which is not in place.
	Newer(crate::release::Newer),
	/// What interrupts the person now.
	Inbox(Arc<Inbox>),
	/// The keys of the projects, without what they say.
	Keys(Arc<Keys>),
	/// How adding a device goes, while one is being added.
	Linking(Option<Arc<Linking>>),
	/// How it is with the computer that has the projects. Only a device is told, and the first of all.
	There(Arc<There>),
	/// What a window of another computer asked with that number will be done, and only once. It is for
	/// the connection with it, and doesn't get to the window.
	Heard(u64),
}

/// The way in to the engine's thread, which ends when the last copy of this is gone.
#[derive(Clone)]
pub struct Engine {
	pub(crate) inbox: Sender<Message>,
}

pub(crate) enum Message {
	Command(Command),
	/// What to do with what some work outside the thread found out.
	Apply(Box<dyn FnOnce(&mut State) + Send>),
	/// The same, when the work was for a window.
	ApplyFor(Viewer, Box<dyn FnOnce(&mut State) + Send>),
	/// A window opens in another computer. It hears what the engine tells, asks for things and, one
	/// day, leaves.
	Enter(Viewer, Option<Print>, Sender<Update>),
	/// What is done only the first time that it comes says which one it is.
	Ask(Viewer, Command, Option<Once>),
	Leave(Viewer),
	/// See [`Engine::tell_failure`].
	Failed(Failure),
	/// See [`Engine::far_picture`].
	Picture(PathBuf, Sender<Vec<u8>>),
	/// See [`Engine::far_folders`].
	Folders(Option<PathBuf>, Sender<Folders>),
	/// End. What is given goes when all that was running has ended.
	Close(Sender<()>),
}

impl Engine {
	pub fn start(data: Data) -> (Self, Receiver<Update>) {
		let (settings, ids) = (Settings::default(), Ids::default());
		let webs = Webs::default();
		let places = Places::default();
		Self::spawn(data, None, settings, ids, places, webs, Listen::default())
	}

	/// Starts with what is kept in the database at `path`, made if it is not there, and keeps it
	/// saved. The settings are told first, then the world.
	pub fn open(path: &Path) -> Result<(Self, Receiver<Update>), StoreError> {
		Self::open_at(path, Listen::default())
	}

	/// The same, saying where the devices come in.
	pub fn open_at(path: &Path, listen: Listen) -> Result<(Self, Receiver<Update>), StoreError> {
		let (store, data, settings, ids) = Store::open(path)?;
		// Before anything can draw one. If it can't be known which are named, all stay.
		if let (Some(folder), Ok(named)) = (path.parent(), store.naming_previews()) {
			crate::previews::sweep(&folder.join(crate::previews::FOLDER), &named);
		}
		let places = path.parent().map(Places::new).unwrap_or_default();
		let webs = path.parent().map(Webs::new).unwrap_or_default();
		let store = Some(store);
		Ok(Self::spawn(
			data, store, settings, ids, places, webs, listen,
		))
	}

	fn spawn(
		data: Data,
		store: Option<Store>,
		settings: Settings,
		ids: Ids,
		places: Places,
		webs: Webs,
		listen: Listen,
	) -> (Self, Receiver<Update>) {
		let (inbox, messages) = async_channel::unbounded();
		let (updates, outbox) = async_channel::unbounded();
		let keys = KeyState::new(store.is_some());
		let state = State {
			data,
			store,
			settings,
			ids,
			places,
			browsing: Browsing::default(),
			clients: Clients::new(updates),
			inbox: inbox.downgrade(),
			closed: HashMap::new(),
			removed: None,
			releases: None,
			bots: Bots::default(),
			looks: Looks::default(),
			pages: Pages::default(),
			board: BoardState::default(),
			reach: reach::Kept::default(),
			webs,
			writers: Writers::default(),
			pulls: Pulls::default(),
			others: Others::default(),
			uploads: Uploads::default(),
			ringer: Ringer::default(),
			accounts: Accounts::default(),
			keys,
			links: Links::new(listen),
			proofs: Proofs::default(),
		};
		thread::Builder::new()
			.name("engine".into())
			.spawn(move || state.run(&messages))
			.expect("the system can start a thread");
		(Self { inbox }, outbox)
	}

	/// Asks for something. What comes of it arrives as an [`Update`].
	pub fn send(&self, command: Command) {
		// If nobody hears it, the channel of the updates closes too, which is what the window hears.
		self.inbox.try_send(Message::Command(command)).ok();
	}

	/// Whether it does nothing any more, because it was closed or because it failed.
	pub fn has_ended(&self) -> bool {
		self.inbox.is_closed()
	}

	/// Tells everybody of something around the engine that did not work.
	pub fn tell_failure(&self, failure: Failure) {
		let tell = Message::Apply(Box::new(|state| state.tell(Update::Failed(failure))));
		self.inbox.try_send(tell).ok();
	}

	/// Goes on from `data`, as if it had started with it.
	#[cfg(feature = "sample")]
	pub fn show(&self, data: Data) {
		let show = Message::Apply(Box::new(move |state| {
			state.data = data;
			state.bots = Bots::default();
			state.tell_world();
			state.start_bots();
		}));
		self.inbox.try_send(show).ok();
	}

	/// Tells the window of something that didn't work before there was an engine.
	pub fn tell_failure(&self, failure: Failure) {
		self.inbox.try_send(Message::Failed(failure)).ok();
	}

	/// Gives the bots who thinks for them. Until then they hear the person and say nothing, and
	/// their tasks wait.
	pub fn set_mind(&self, mind: Arc<dyn Mind>) {
		let set = Message::Apply(Box::new(move |state| state.set_mind(mind)));
		self.inbox.try_send(set).ok();
	}

	/// Ends the engine, for everyone that has it, and waits until no agent runs and all is saved.
	pub fn close(&self) -> impl Future<Output = ()> + use<> {
		let (closing, closed) = async_channel::bounded(1);
		// If it isn't heard it has already ended, and then `closing` is gone too.
		self.inbox.try_send(Message::Close(closing)).ok();
		async move {
			closed.recv().await.ok();
		}
	}
}

/// All there is when the engine starts.
#[derive(Clone, Debug, Default)]
pub struct Data {
	pub world: World,
	pub conversations: HashMap<TaskId, Arc<Conversation>>,
	pub changes: HashMap<TaskId, Arc<Changes>>,
	pub bots: bots::Kept,
	pub computer: Arc<Computer>,
	pub summaries: HashMap<(ProjectId, Period), Arc<Summary>>,
	pub tasks_pages: HashMap<ProjectId, Arc<TasksPage>>,
	pub usage: HashMap<Period, Arc<Usage>>,
	pub accounts: Arc<[AccountUse]>,
	pub agents: Agents,
	pub board: BoardData,
	/// The files of each project and of the copy of each task, since somebody looked for one.
	pub files: HashMap<Beside, Arc<[ProjectFile]>>,
	/// What a message of each task can bring, since somebody wrote one.
	pub at_hand: HashMap<TaskId, Arc<AtHand>>,
	/// What [`Command::FindAgents`] finds when there is no database, and so nothing is looked for.
	pub available: Arc<[Available]>,
	pub reviews: HashMap<TaskId, ReviewData>,
	/// Code that is drawn and in no disk.
	#[cfg(feature = "sample")]
	pub code: HashMap<CodeOf, crate::sample::DrawnCode>,
	/// Webs that no program serves.
	#[cfg(feature = "sample")]
	pub webs: HashMap<TaskId, crate::web::Web>,
	pub harnesses: Harnesses,
	/// The conversations where the harness of each project is made.
	pub harness_talks: HashMap<ProjectId, Arc<Conversation>>,
	pub keys: Keys,
}

/// What the engine's thread owns. Each part of the engine adds its own `impl State` in its file.
pub(crate) struct State {
	pub(crate) data: Data,
	/// Before `clients`: once the window sees that channel close, the database is free.
	pub(crate) store: Option<Store>,
	pub(crate) settings: Settings,
	pub(crate) ids: Ids,
	pub(crate) places: Places,
	pub(crate) browsing: Browsing,
	pub(crate) clients: Clients,
	/// Weak, so the thread ends with the last [`Engine`].
	inbox: WeakSender<Message>,
	closed: HashMap<TaskId, Closed>,
	/// Where the project that was removed was, and since when it is.
	pub(crate) removed: Option<(usize, Instant)>,
	pub(crate) bots: Bots,
	pub(crate) looks: Looks,
	pub(crate) pages: Pages,
	pub(crate) board: BoardState,
	pub(crate) reach: reach::Kept,
	pub(crate) webs: Webs,
	pub(crate) writers: Writers,
	pub(crate) pulls: Pulls,
	pub(crate) others: Others,
	pub(crate) uploads: Uploads,
	pub(crate) ringer: Ringer,
	pub(crate) accounts: Accounts,
	pub(crate) keys: KeyState,
	pub(crate) links: Links,
	/// What gives orders to what watches for newer versions of Astreo, if something does.
	pub(crate) releases: Option<std::sync::mpsc::Sender<crate::release::Order>>,
	pub(crate) proofs: Proofs,
}

/// Lets work outside the engine's thread change what the thread owns, as many times as it needs.
#[derive(Clone)]
pub(crate) struct Back(WeakSender<Message>, Option<Viewer>);

impl Back {
	pub(crate) fn engine(&self) -> WeakSender<Message> {
		self.0.clone()
	}

	/// Runs `change` in the engine's thread. Returns false when the engine is gone, and the work should end.
	pub(crate) fn apply(&self, change: impl FnOnce(&mut State) + Send + 'static) -> bool {
		let change = Box::new(change);
		let message = match self.1 {
			Some(viewer) => Message::ApplyFor(viewer, change),
			None => Message::Apply(change),
		};
		self.0
			.upgrade()
			.is_some_and(|inbox| inbox.try_send(message).is_ok())
	}
}

/// A task that was just closed, and where it was.
struct Closed {
	project: ProjectId,
	position: usize,
	task: Arc<Task>,
}

impl State {
	fn run(mut self, messages: &Receiver<Message>) {
		// If something fails inside, what runs in the tasks ends all the same. What was half done is
		// not saved.
		let listened = catch_unwind(AssertUnwindSafe(|| self.listen(messages)));
		// It is let go at the end, after the database.
		let _closing = listened.ok().flatten();
		// What is said from now on is for nobody.
		messages.close();
		self.leave_links();
		self.leave_windows();
		self.leave_webs();
		self.leave_places();
		if let Some(mind) = self.bots.take_mind() {
			// Nobody may be left waiting for an answer that is not going to come.
			while messages.try_recv().is_ok() {}
			mind.close();
		}
		drop(self);
	}

	/// Does what it is asked until it is closed, and gives who waits for that.
	fn listen(&mut self, messages: &Receiver<Message>) -> Option<Sender<()>> {
		// It could come back only until Astreo closed.
		let removed = self.data.world.removed.take();
		if self.store.is_some() {
			self.rest_tasks();
			self.tell_settings();
		}
		self.tell_unread();
		self.read_harnesses();
		self.read_permissions();
		self.count_visits();
		self.tell_harnesses();
		self.tell_harness_talks();
		self.tell_world();
		if *self.data.computer != Computer::default() {
			self.tell_computer();
		}
		self.load_accounts();
		self.load_held();
		// What waits already is not news.
		self.tell_notices();
		if self.store.is_some() {
			self.tell_place();
			self.check_folders();
			self.look_for_merged();
			self.read_wanted_pages();
			self.load_board();
			self.tell_drafts();
			self.load_others();
			self.load_pulls();
			self.load_keys();
		}
		if self.data.keys != Keys::default() {
			self.tell_keys();
		}
		if let Some(project) = removed {
			self.forget_all_of(&project);
		}
		self.start_bots();
		self.load_devices();
		while let Ok(message) = messages.recv_blocking() {
			match message {
				Message::Command(command) => {
					self.work_for(Some(Viewer::HERE));
					self.handle(command);
				}
				Message::Ask(viewer, command, once) => {
					if self.clients.has(viewer) {
						self.work_for(Some(viewer));
						let is_first = once.is_none_or(|once| self.is_first(once));
						if let Some(once) = once {
							// Before what comes of it, which has it too.
							(self.clients).tell_only(viewer, Update::Heard(once.number));
						}
						if is_first {
							self.handle(command);
						}
					}
				}
				Message::Apply(change) => change(self),
				Message::ApplyFor(viewer, change) => {
					self.work_for(Some(viewer));
					change(self);
				}
				Message::Enter(viewer, device, updates) => self.enter(viewer, device, updates),
				Message::Leave(viewer) => self.leave(viewer),
				Message::Failed(failure) => self.tell(Update::Failed(failure)),
				// They are in this computer, and the window reads them by itself.
				Message::Picture(..) | Message::Folders(..) => {}
				Message::Close(closing) => return Some(closing),
			}
			self.work_for(None);
			self.save();
			self.save_bots();
			self.keep_awake();
			self.read_wanted_pages();
			self.tell_board();
			self.tell_notices();
		}
		None
	}

	/// For what goes on for everybody, whoever asked for it first.
	pub(crate) fn back_for_all(&self) -> Back {
		Back(self.inbox.clone(), None)
	}

	pub(crate) fn back(&self) -> Back {
		Back(self.inbox.clone(), self.clients.asking())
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
				// What waits for it has to know that it is not going to come.
				match panic::catch_unwind(AssertUnwindSafe(work)) {
					Ok(found) => back.apply(move |state| apply(state, found)),
					Err(_) => back.apply(|state| state.tell(Update::Failed(Failure::Job))),
				}
			})
			.expect("the system can start a thread");
	}

	fn handle(&mut self, command: Command) {
		match command {
			Command::OpenTask(task) => {
				self.load_conversation(task);
				self.tell_conversation(task);
				self.tell_changes(task);
				self.open_place(task);
				self.tell_review(task);
				self.show_pull(task);
			}
			Command::CloseTask(task) => self.close(task, Closing::ByPerson),
			Command::RenameTask { task, name } => self.rename_task(task, &name),
			Command::UndoClose(task) => self.undo_close(task),
			Command::Say { task, text } => self.say(task, text),
			Command::Stop(task) => self.stop_agent(task),
			Command::Retry(task) => self.retry_agent(task),
			Command::SetMode { task, mode } => self.set_agent_mode(task, mode),
			Command::SetModel { task, model } => self.set_agent_model(task, model),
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
			Command::AddProject { path } => self.add_projects(vec![path]),
			Command::AddProjects(paths) => self.add_projects(paths),
			Command::RemoveProject(project) => self.remove_project(project),
			Command::UndoRemove(project) => self.undo_remove(project),
			Command::RenameProject { project, name } => self.rename_project(project, &name),
			Command::MoveProject { project, to } => self.move_project(project, to),
			Command::PointProject { project, path } => self.point_project(project, path),
			Command::NewTask {
				project,
				text,
				agent,
				model,
				base,
			} => self.new_task(project, text, agent, model, base),
			Command::SetDraft { project, text } => self.set_draft(project, &text),
			Command::SetTaskDraft(task, draft) => self.set_task_draft(task, &draft),
			Command::LookAtBases(project) => self.look_at_bases(project),
			Command::BeginGit(project) => self.begin_git(project),
			Command::FindAgents => self.find_agents(),
			Command::Review(task, command) => self.review(task, command),
			Command::CheckFolders => {
				self.check_folders();
				self.look_for_merged();
				self.refresh_page();
			}
			Command::ChangeSettings { was, to } => {
				let settings = self.settings.changed(&was, to);
				self.settings_asked(settings);
			}
			Command::TakePhoto(photo) => self.take_photo(photo),
			Command::LookAtComputer => self.look_at_computer(),
			Command::MeasureComputer => self.measure_computer(),
			Command::MeasureCopies => self.measure_copies(),
			Command::DeleteClosedCopies => self.delete_closed_copies(),
			Command::Connect(service) => self.connect(service),
			Command::StopConnecting => self.stop_connecting(),
			Command::Disconnect(service) => self.disconnect(service),
			Command::StartWithComputer(on) => self.start_with_computer(on),
			Command::ForgetDevice(device) => self.forget_device(device),
			Command::RememberPlace(place) => self.remember_place(place),
			Command::OpenSummary { project, period } => self.open_summary(project, period),
			Command::OpenTasks(project) => self.open_tasks(project),
			Command::Bot(command) => self.handle_bots(command),
			Command::OpenUsage(period) => self.open_usage(period),
			Command::Agents(request) => self.agents_asked(request),
			Command::Board(command) => self.board_command(command),
			Command::Reach(asked) => self.reach(asked),
			Command::Web(task, command) => self.web_command(task, command),
			Command::FindWriters => self.find_writers(),
			Command::SignIn(agent) => self.sign_in(agent),
			Command::StopSigningIn(agent) => self.stop_signing_in(agent),
			Command::Code(of, command) => self.browse(of, command),
			Command::Pull(command) => self.pull_command(command),
			Command::Others(command) => self.others_command(command),
			Command::KeepGuardrail {
				proposal,
				scope,
				replaces,
			} => self.keep_guardrail(proposal, scope, replaces, |state, kept| {
				if let Err(failure) = kept {
					state.tell(Update::Failed(failure));
				}
			}),
			Command::RemoveGuardrail(id) => {
				if let Err(failure) = self.remove_guardrail(&id) {
					self.tell(Update::Failed(failure));
				}
			}
			Command::AnswerSofter { number, yes } => self.answer_softer(number, yes),
			Command::RepairHarness(scope) => self.repair_harness(scope),
			Command::SeeGuardrails { project, area } => self.see_guardrails(project, area),
			Command::ChangePermissions { project, was, to } => {
				self.change_permissions(project, &was, &to);
			}
			Command::SayOfHarness { project, text } => self.say_of_harness(project, text),
			Command::StopOfHarness(project) => self.stop_of_harness(project),
			Command::RetryOfHarness(project) => self.retry_of_harness(project),
			Command::WatchReleases(releases) => self.watch_releases(releases),
			Command::UpdateNow => self.order_releases(crate::release::Order::Now),
			Command::Terminal(task, command) => self.terminal_command(task, command),
			Command::Notice(command) => self.notice_command(command),
			Command::Key(command) => self.key_command(command),
			Command::Link(command) => self.link_command(command),
		}
	}

	pub(crate) fn close(&mut self, id: TaskId, how: Closing) {
		self.forget_web(id);
		self.leave_place(id);
		self.leave_pull(id);
		// While it is still among the open ones, which say where its branch is.
		self.note_commits(id);
		for known in &mut self.data.world.projects {
			if let Some(position) = known.tasks.iter().position(|task| task.id == id) {
				let task = Arc::make_mut(known).tasks.remove(position);
				let project = known.id;
				self.keep_closed(&task);
				let closed = Closed {
					project,
					position,
					task: task.clone(),
				};
				self.closed.insert(id, closed);
				self.tell_world();
				self.note_closing(&task, how);
				return;
			}
		}
	}

	fn undo_close(&mut self, id: TaskId) {
		let Some(Closed {
			project,
			position,
			task,
		}) = self.closed.remove(&id)
		else {
			return;
		};
		// It may have come back from the list of the closed ones.
		if self.data.world.task(id).is_some() {
			return;
		}
		let projects = &mut self.data.world.projects;
		if let Some(project) = projects.iter_mut().find(|known| known.id == project) {
			let tasks = &mut Arc::make_mut(project).tasks;
			tasks.insert(position.min(tasks.len()), task);
			self.forget_kept(id);
			self.tell_world();
			self.refresh_page();
			self.follow_pull(id);
		}
	}

	/// The closed tasks of a project that is gone have nowhere to come back to.
	pub(crate) fn take_closed(&mut self, project: ProjectId) -> Vec<TaskId> {
		let closed = self
			.closed
			.extract_if(|_, closed| closed.project == project);
		closed.map(|(task, _)| task).collect()
	}

	pub(crate) fn say(&mut self, task: TaskId, text: Written) {
		let text = text.trimmed();
		if text.is_empty() || !self.load_conversation(task) {
			return;
		}
		if self.say_to_called(task, &text) {
			return;
		}
		self.note_changes_asked(task);
		if self.say_at_work(task, &text) {
			return;
		}
		let conversation = Arc::make_mut(self.data.conversations.entry(task).or_default());
		let said = Entry::Person { text: text.clone() };
		conversation.entries.push(Arc::new(said));
		self.tell_conversation(task);
		self.start_agent(task, text);
	}

	fn answer(&mut self, task: TaskId, question: QuestionId, text: String) {
		self.load_conversation(task);
		if self.answer_at_work(task, question, &text) {
			return;
		}
		let Some(conversation) = self.data.conversations.get_mut(&task) else {
			return;
		};
		// A question is answered once, however many places it was shown in.
		let answered = |entry: &Arc<Entry>| matches!(&**entry, Entry::Question(asked) if asked.id == question && asked.answer.is_some());
		if conversation.entries.iter().any(answered) {
			return;
		}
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
		self.start_agent_with(task, question, text);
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
			self.save_mark(task, path, read);
			self.tick(task, path, read);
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

	fn rename_task(&mut self, id: TaskId, name: &str) {
		let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
		if !name.is_empty() {
			self.change_task(id, |task| task.title = name);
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
		self.clients.tell(update);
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
			missing: false,
			git: false,
			tasks: vec![task(1, "one"), task(2, "two"), task(3, "three")],
		};
		let world = World {
			projects: vec![Arc::new(project)],
			..World::default()
		};
		Engine::start(Data {
			world,
			..Data::default()
		})
	}

	fn next_titles(updates: &Receiver<Update>) -> Vec<String> {
		loop {
			match updates.recv_blocking() {
				Ok(Update::World(world)) => {
					return world.tasks().map(|task| task.title.clone()).collect();
				}
				Ok(Update::Harnesses(_)) => {}
				other => panic!("expected the world, got {other:?}"),
			}
		}
	}

	#[test]
	fn a_task_is_never_left_without_a_name() {
		let (engine, updates) = engine();
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
		for name in ["  ", " first \n of  all "] {
			engine.send(Command::RenameTask {
				task: TaskId(1),
				name: name.into(),
			});
		}
		assert_eq!(next_titles(&updates), ["first of all", "two", "three"]);
	}

	#[test]
	fn a_closed_task_comes_back_to_its_place() {
		let (engine, updates) = engine();
		assert_eq!(next_titles(&updates), ["one", "two", "three"]);
		engine.send(Command::CloseTask(TaskId(2)));
		assert_eq!(next_titles(&updates), ["one", "three"]);
		// Somebody else closes another one before the first is undone.
		engine.send(Command::CloseTask(TaskId(3)));
		assert_eq!(next_titles(&updates), ["one"]);
		engine.send(Command::UndoClose(TaskId(2)));
		assert_eq!(next_titles(&updates), ["one", "two"]);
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
