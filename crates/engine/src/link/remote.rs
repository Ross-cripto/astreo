//! The engine of a device: what the window asks goes to the computer that has the projects, and what
//! its engine tells comes from there.
//!
//! The connection is lost and comes back. What was asked and not heard is asked again, and what the
//! window looks at is told again, whole.

use std::{
	cell::{Cell, RefCell},
	collections::HashMap,
	io,
	path::{Path, PathBuf},
	rc::Rc,
	sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
	thread,
	time::{Duration, Instant, SystemTime},
};

use async_channel::{Receiver, Sender};
use tokio::{
	io::{AsyncRead, AsyncWrite},
	net::UnixStream,
	sync::Notify,
	task::{AbortHandle, LocalSet, spawn_blocking, spawn_local},
	time::{sleep, timeout},
};

use super::{
	Connection, LinkCommand, There,
	asked::{Asked, NotArrived},
	call::{self, Home, Missing},
	far::{Line, PageHere, TerminalHere},
	folders::Folders,
	identity::Identity,
	pair,
	talk::{
		Ask, Got, Hello, News, PROTOCOL, PageThere, SessionThere, StageThere, Talking, Tell, Want,
		WebThere, Whose, read, write, write_short,
	},
	wire::{self, Lane, Out, Parcel},
};
use crate::{
	BotId, Command, Conversation, Engine, Failure, StoreError, TaskId, Update, background,
	board::BoardCommand,
	bots::{self, BotCommand, Said, Talk, What},
	browse::{CodeCommand, CodeOf},
	browser::Page,
	conversation::Entry,
	engine::Message,
	notices::NoticeCommand,
	reach::{BIGGEST, CopyFailure, Dropped, Reach, Reached, read_whole},
	release::Order,
	terminal::{Opened, Session, Stage},
	web::{Web, WebCommand},
};

pub(super) const SOON: Duration = Duration::from_secs(8);
/// How long to wait before each try, and then the last one each time.
const WAITS: [Duration; 4] = [
	Duration::from_millis(300),
	Duration::from_secs(1),
	Duration::from_secs(2),
	Duration::from_secs(5),
];
/// Between two computers that don't understand each other, until one is updated.
const WAIT_UPDATE: Duration = Duration::from_secs(60);
/// What is asked when the window closes has this long to arrive.
const GOODBYE: Duration = Duration::from_secs(1);
/// The tasks that are told again when the connection comes back, which are the last that were opened.
/// Any other is asked for when the person opens it.
const TASKS_KEPT: usize = 8;
const ADDRESSES_KEPT: usize = 12;
pub(super) const FILE: Duration = Duration::from_secs(600);

impl Engine {
	/// The one of the computer that has the projects, of which this one is a device. `folder` is the
	/// one of Astreo in this computer.
	pub fn of(home: Home, folder: &Path) -> io::Result<(Self, Receiver<Update>)> {
		let place = There {
			name: home.name.clone(),
			connection: Connection::Away,
			here: false,
		};
		let me = Identity::open(folder)?;
		let (asked, lost) = Asked::of(home.print, folder);
		let folder = folder.to_owned();
		let way = Way::Far {
			me,
			home: RefCell::new(home),
			folder,
		};
		Self::at(place, way, asked, lost)
	}

	/// The one that runs without a window in this same computer and lets them in by `socket`, if
	/// there is one.
	pub fn beside(socket: &Path) -> io::Result<(Self, Receiver<Update>)> {
		std::os::unix::net::UnixStream::connect(socket)?;
		let place = There {
			name: crate::computer::name(),
			connection: Connection::Away,
			here: true,
		};
		let way = Way::Here(socket.to_owned());
		Self::at(place, way, Asked::default(), Vec::new())
	}

	fn at(
		there: There,
		way: Way,
		asked: Asked,
		lost: Vec<NotArrived>,
	) -> io::Result<(Self, Receiver<Update>)> {
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_all()
			.build()?;
		let (inbox, messages) = async_channel::unbounded();
		let (updates, outbox) = async_channel::unbounded();
		thread::Builder::new().name("link".into()).spawn(move || {
			let remote = Rc::new(Remote::new(there, way, asked, updates));
			remote.tell_there();
			remote.tell_what_waits(lost);
			let inside = LocalSet::new();
			runtime.block_on(inside.run_until(remote.run(&messages)));
		})?;
		Ok((Self { inbox }, outbox))
	}

	/// A picture of the person's or of a bot, which the engine told of by its path and that is in the
	/// other computer.
	pub fn far_picture(
		&self,
		path: PathBuf,
	) -> impl Future<Output = Option<Vec<u8>>> + Send + use<> {
		let (answer, answered) = async_channel::bounded(1);
		self.inbox.try_send(Message::Picture(path, answer)).ok();
		async move { answered.recv().await.ok() }
	}

	/// The folders inside one of the other computer, or inside the home of the person there.
	pub fn far_folders(
		&self,
		at: Option<PathBuf>,
	) -> impl Future<Output = Option<Folders>> + Send + use<> {
		let (answer, answered) = async_channel::bounded(1);
		self.inbox.try_send(Message::Folders(at, answer)).ok();
		async move { answered.recv().await.ok() }
	}
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Parcel for Ask {
	type Memory = ();
	type Key = ();

	fn lane(&self) -> Lane {
		match self {
			Self::Do { command, .. } => match &**command {
				Command::TakePhoto(_) | Command::Reach(Reach::Copy { .. }) | Command::Link(_) => {
					Lane::Files
				}
				_ => Lane::Talk,
			},
			Self::Files(..) => Lane::Files,
			_ => Lane::Talk,
		}
	}

	fn key(&self) -> Option<()> {
		None
	}

	fn pack(self, (): &mut ()) -> Option<Vec<u8>> {
		match self {
			Self::Terminal(..) | Self::Page(..) | Self::Seen(_) => write_short(&self),
			_ => write(&self),
		}
		.ok()
	}
}

/// How each thing that the window asks gets there.
enum Road {
	/// It changes something: it has to arrive, and once.
	Do,
	/// It says what the window looks at, and the answer can be lost as well: the last of each is asked
	/// again when the connection comes back.
	Look(Looking),
	/// The window doesn't look at that any more.
	Leave(Looking),
	/// It is of no use later.
	Now,
	/// It is a file of this computer, which has to be read here.
	Bring,
	/// It happens in the screen of the other computer, or is only for who is at it.
	OnlyThere,
	/// It is about the program of this computer.
	Here,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Looking {
	Task(TaskId),
	/// The page of a project: there is one in each window.
	Project,
	Usage,
	Board,
	Code(CodeOf),
	/// What is asked about the code that is open.
	InCode(CodeOf),
	Bot,
	Notices,
	Agents,
	Reach,
	ReachTask,
	Lines,
	Web(TaskId),
	Bases,
	Computer,
	Available,
	Writers,
	Copies,
	Place,
}

/// Without a default: whoever adds something to ask says here how it travels.
fn road(command: &Command) -> Road {
	match command {
		Command::OpenTask(task) => Road::Look(Looking::Task(*task)),
		Command::OpenSummary { .. } | Command::OpenTasks(_) => Road::Look(Looking::Project),
		Command::OpenUsage(_) => Road::Look(Looking::Usage),
		Command::LookAtBases(_) => Road::Look(Looking::Bases),
		Command::LookAtComputer => Road::Look(Looking::Computer),
		Command::MeasureCopies => Road::Look(Looking::Copies),
		Command::FindAgents => Road::Look(Looking::Available),
		Command::FindWriters => Road::Look(Looking::Writers),
		Command::RememberPlace(_) => Road::Look(Looking::Place),
		Command::Board(BoardCommand::Watch) => Road::Look(Looking::Board),
		Command::Notice(NoticeCommand::Looking(_)) => Road::Look(Looking::Notices),
		Command::Agents(crate::AgentRequest::Open) => Road::Look(Looking::Agents),
		Command::Web(task, WebCommand::Look) => Road::Look(Looking::Web(*task)),
		Command::Bot(BotCommand::Open(_)) => Road::Look(Looking::Bot),
		Command::Bot(BotCommand::Leave) => Road::Leave(Looking::Bot),
		Command::Code(of, CodeCommand::Open { .. }) => Road::Look(Looking::Code(*of)),
		Command::Code(of, CodeCommand::Close) => Road::Leave(Looking::Code(*of)),
		Command::Code(of, _) => Road::Look(Looking::InCode(*of)),
		Command::Reach(reach) => match reach {
			Reach::Everything { .. } => Road::Look(Looking::Reach),
			Reach::FromTask(_) => Road::Look(Looking::ReachTask),
			Reach::Lines { .. } => Road::Look(Looking::Lines),
			Reach::Copy { .. } => Road::Bring,
			Reach::Used(_) => Road::Do,
		},
		Command::TakePhoto(_) => Road::Bring,
		Command::MeasureComputer | Command::CheckFolders => Road::Now,
		Command::Connect(_)
		| Command::SignIn(_)
		| Command::Link(LinkCommand::Add(_) | LinkCommand::LetIn | LinkCommand::Stop) => Road::OnlyThere,
		Command::WatchReleases(_) | Command::UpdateNow => Road::Here,
		// Their folders are of the other computer: they were chosen with `Engine::far_folders`.
		Command::AddProject { .. }
		| Command::AddProjects(_)
		| Command::PointProject { .. }
		| Command::CloseTask(_)
		| Command::RenameTask { .. }
		| Command::UndoClose(_)
		| Command::Say { .. }
		| Command::Stop(_)
		| Command::Retry(_)
		| Command::SetMode { .. }
		| Command::SetModel { .. }
		| Command::Answer { .. }
		| Command::MarkRead { .. }
		| Command::PinBot { .. }
		| Command::RemoveProject(_)
		| Command::UndoRemove(_)
		| Command::RenameProject { .. }
		| Command::MoveProject { .. }
		| Command::NewTask { .. }
		| Command::BeginGit(_)
		| Command::SetDraft { .. }
		| Command::SetTaskDraft(..)
		| Command::Review(..)
		| Command::ChangeSettings { .. }
		| Command::ChangePermissions { .. }
		| Command::CloseHost { .. }
		| Command::UndoCloseHost
		| Command::Bot(_)
		| Command::DeleteClosedCopies
		| Command::StopConnecting
		| Command::Disconnect(_)
		| Command::StartWithComputer(_)
		| Command::ForgetDevice(_)
		| Command::Agents(_)
		| Command::Board(_)
		| Command::Web(..)
		| Command::StopSigningIn(_)
		| Command::Pull(_)
		| Command::Others(_)
		| Command::KeepGuardrail { .. }
		| Command::RemoveGuardrail(_)
		| Command::AnswerSofter { .. }
		| Command::SeeGuardrails { .. }
		| Command::RepairHarness(_)
		| Command::SayOfHarness { .. }
		| Command::StopOfHarness(_)
		| Command::RetryOfHarness(_)
		| Command::Terminal(..)
		| Command::Notice(_)
		| Command::Link(_)
		| Command::Key(_) => Road::Do,
	}
}

/// Why it ended.
enum End {
	Lost,
	TakenOut,
	/// The other one is newer, or this one is.
	Versions {
		theirs_is_newer: bool,
	},
}

/// How to get to the engine.
enum Way {
	/// It is in another computer. What is known of it is kept in `folder`.
	Far {
		me: Arc<Identity>,
		home: RefCell<Home>,
		folder: PathBuf,
	},
	/// It is in this one, and lets the windows in by this socket.
	Here(PathBuf),
}

struct Remote {
	way: Way,
	/// This computer's copy of Astreo follows what the person chose in the other one.
	alone: Cell<Option<bool>>,
	releases: RefCell<Option<mpsc::Sender<Order>>>,
	updates: Sender<Update>,
	line: Arc<Line>,
	there: RefCell<There>,
	connecting: RefCell<Option<AbortHandle>>,
	/// What came the first time doesn't come again: where the person was, and what they were writing.
	greeted: Cell<bool>,
	/// The run of the other one. In another, the numbers of what is alive are others.
	theirs: Cell<Option<u64>>,
	taken_out: Cell<bool>,
	asked: RefCell<Asked>,
	/// The first number that was not asked before in this connection.
	fresh: Cell<u64>,
	arrived: Notify,
	looks: RefCell<Vec<(Looking, Arc<Command>)>>,
	conversations: RefCell<HashMap<Talking, Arc<Conversation>>>,
	talks: RefCell<HashMap<BotId, Vec<Arc<Said>>>>,
	terminals: RefCell<HashMap<u64, TerminalHere>>,
	pages: RefCell<HashMap<u64, PageHere>>,
	/// The person did something, and it is worth trying again at once.
	hurry: Notify,
}

impl Remote {
	fn new(there: There, way: Way, asked: Asked, updates: Sender<Update>) -> Self {
		Self {
			way,
			alone: Cell::default(),
			releases: RefCell::default(),
			updates,
			line: Arc::default(),
			there: RefCell::new(there),
			connecting: RefCell::default(),
			greeted: Cell::default(),
			theirs: Cell::default(),
			taken_out: Cell::default(),
			asked: RefCell::new(asked),
			fresh: Cell::default(),
			arrived: Notify::new(),
			looks: RefCell::default(),
			conversations: RefCell::default(),
			talks: RefCell::default(),
			terminals: RefCell::default(),
			pages: RefCell::default(),
			hurry: Notify::new(),
		}
	}

	/// Of what was asked before this window opened.
	fn tell_what_waits(&self, lost: Vec<NotArrived>) {
		let (mut drafts, mut of_tasks) = (Vec::new(), Vec::new());
		for (_, command) in self.asked.borrow().all() {
			match &**command {
				Command::SetDraft { project, text } => drafts.push((*project, text.clone())),
				Command::SetTaskDraft(task, draft) => of_tasks.push((*task, draft.clone())),
				_ => {}
			}
		}
		self.tell(Update::TaskDrafts(of_tasks));
		self.tell(Update::Drafts(drafts));
		for what in lost {
			self.tell(Update::Failed(Failure::NotArrived(what)));
		}
	}

	async fn run(self: Rc<Self>, messages: &Receiver<Message>) {
		let connecting = spawn_local(self.clone().stay_connected());
		*self.connecting.borrow_mut() = Some(connecting.abort_handle());
		// It is let go at the end.
		let mut _closing = None;
		while let Ok(message) = messages.recv().await {
			match message {
				Message::Command(command) => self.clone().take(command),
				Message::Picture(path, answer) => {
					self.look_for(Want::Picture(path), FILE, move |got| {
						if let Got::File(file) = got {
							answer.try_send(file).ok();
						}
					});
				}
				Message::Folders(at, answer) => {
					self.look_for(Want::Folders(at), SOON, move |got| {
						if let Got::Folders(folders) = got {
							answer.try_send(folders).ok();
						}
					});
				}
				Message::Close(closing) => {
					_closing = Some(closing);
					break;
				}
				// They are for an engine that runs here.
				Message::Failed(failure) => self.tell(Update::Failed(failure)),
				Message::Apply(_)
				| Message::ApplyFor(..)
				| Message::Enter(..)
				| Message::Ask(..)
				| Message::Leave(_) => {}
			}
		}
		messages.close();
		self.all_arrives().await;
		connecting.abort();
	}

	/// Waits a little for what was asked to get there, if there is a way.
	async fn all_arrives(&self) {
		if lock(&self.line.out).is_none() {
			return;
		}
		let all = async {
			while !self.asked.borrow().is_empty() {
				self.arrived.notified().await;
			}
		};
		timeout(GOODBYE, all).await.ok();
	}

	/// This computer works with its own projects again. The other one is told, if it can be.
	fn leave(self: Rc<Self>) {
		let Way::Far { folder, .. } = &self.way else {
			return;
		};
		if let Err(error) = Home::forget(folder) {
			return self.tell(Update::Failed(StoreError::from(error).into()));
		}
		self.taken_out.set(true);
		self.asked.borrow_mut().forget();
		self.ask(Command::Link(LinkCommand::Leave));
		spawn_local(async move {
			self.all_arrives().await;
			if let Some(connecting) = self.connecting.take() {
				connecting.abort();
			}
			self.line.cut();
			self.tell_how(Connection::TakenOut);
		});
	}

	fn order_releases(&self, order: Order) {
		if let Some(releases) = &*self.releases.borrow() {
			releases.send(order).ok();
		}
	}

	fn tell(&self, update: Update) {
		// Nobody listens once the window is gone, and this is about to end.
		self.updates.try_send(update).ok();
	}

	fn tell_how(&self, connection: Connection) {
		let before = std::mem::replace(&mut self.there.borrow_mut().connection, connection);
		// What is taken out stays so, whatever was going on.
		if before == Connection::TakenOut {
			self.there.borrow_mut().connection = before;
		} else if before != connection {
			self.tell_there();
		}
	}

	fn tell_there(&self) {
		self.tell(Update::There(Arc::new(self.there.borrow().clone())));
	}

	/// Gets there and talks until it ends, and says for how long.
	async fn visit(self: &Rc<Self>) -> Result<(End, Duration), Missing> {
		let start;
		let end = match &self.way {
			Way::Far { me, home, .. } => {
				let known = home.borrow().clone();
				let (stream, address) = call::reach(me, &known).await?;
				home.borrow_mut().found_at(address);
				start = Instant::now();
				self.talk(stream).await
			}
			Way::Here(socket) => {
				let stream = UnixStream::connect(socket).await;
				start = Instant::now();
				self.talk(stream.map_err(|_| Missing::Away)?).await
			}
		};
		self.line.cut();
		Ok((end, start.elapsed()))
	}

	async fn stay_connected(self: Rc<Self>) {
		let mut tries = 0;
		loop {
			let end = match self.visit().await {
				Ok((end, lasted)) => {
					if lasted > SOON {
						tries = 0;
					}
					end
				}
				Err(Missing::HungUp) => {
					self.tell_how(Connection::NotLetIn);
					self.wait(tries).await;
					tries += 1;
					continue;
				}
				Err(Missing::Away) => End::Lost,
			};
			match end {
				End::Lost => {
					self.tell_how(Connection::Away);
					self.wait(tries).await;
					tries += 1;
				}
				End::Versions { theirs_is_newer } => {
					self.tell_how(if theirs_is_newer {
						Connection::UpdateThis
					} else {
						Connection::UpdateThat
					});
					sleep(WAIT_UPDATE).await;
				}
				End::TakenOut => {
					// If it can't be deleted it is worth nothing anyway, and it is found out again.
					if let Way::Far { folder, .. } = &self.way {
						Home::forget(folder).ok();
						self.asked.borrow_mut().forget();
					}
					return self.tell_how(Connection::TakenOut);
				}
			}
		}
	}

	async fn wait(&self, tries: usize) {
		let wait = WAITS[tries.min(WAITS.len() - 1)];
		tokio::select! {
			() = sleep(wait) => {}
			() = self.hurry.notified() => {}
			() = slept() => {}
		}
	}

	async fn talk(self: &Rc<Self>, mut stream: impl AsyncRead + AsyncWrite + Unpin) -> End {
		let meeting = async {
			let hello = Hello::of(self.asked.borrow().run, Vec::new());
			pair::tell(&mut stream, &hello).await?;
			pair::hear::<Hello>(&mut stream).await
		};
		let Ok(Ok(hello)) = timeout(SOON, meeting).await else {
			return End::Lost;
		};
		if hello.protocol != PROTOCOL {
			let theirs_is_newer = hello.protocol > PROTOCOL;
			return End::Versions { theirs_is_newer };
		}
		self.keep_addresses(hello.addresses);
		if self.theirs.replace(Some(hello.run)) != Some(hello.run) {
			self.terminals.take();
			self.pages.take();
		}
		for here in self.terminals.borrow_mut().values_mut() {
			here.greeted = false;
		}
		for here in self.pages.borrow_mut().values_mut() {
			here.greeted = false;
		}
		let out = Arc::new(Out::default());
		// First, so that what is told of what the window looks at has them.
		let asked = self.asked.borrow();
		for (number, command) in asked.all() {
			out.put(doing(&asked, *number, command.clone()));
		}
		self.fresh.set(asked.next());
		drop(asked);
		for (_, look) in &*self.looks.borrow() {
			out.put(Ask::Look(look.clone()));
		}
		*lock(&self.line.out) = Some(out.clone());
		self.tell_how(Connection::On);
		let (from, to) = tokio::io::split(stream);
		tokio::select! {
			_ = out.send(to) => {}
			_ = wire::hear(from, |bytes| self.hear(read(&bytes)?)) => {}
			() = slept() => {}
		}
		self.greeted.set(true);
		if self.taken_out.get() {
			End::TakenOut
		} else {
			End::Lost
		}
	}

	/// Where the other one says that it is now, for when it isn't where it was.
	fn keep_addresses(&self, now: Vec<std::net::SocketAddr>) {
		let Way::Far { home, folder, .. } = &self.way else {
			return;
		};
		// The person is leaving it, and it would be there again.
		if self.taken_out.get() {
			return;
		}
		let mut home = home.borrow_mut();
		let before = home.addresses.clone();
		let first = before.first().copied();
		home.addresses = first.into_iter().chain(now).collect();
		for address in before {
			if !home.addresses.contains(&address) {
				home.addresses.push(address);
			}
		}
		let mut seen = Vec::new();
		home.addresses.retain(|address| {
			let new = !seen.contains(address);
			seen.push(*address);
			new
		});
		home.addresses.truncate(ADDRESSES_KEPT);
		// Without it the next time it looks where it was before.
		home.write(folder).ok();
	}

	fn take(self: Rc<Self>, command: Command) {
		if matches!(command, Command::Link(LinkCommand::Leave)) {
			return self.leave();
		}
		match road(&command) {
			Road::OnlyThere if matches!(self.way, Way::Here(_)) => self.ask(command),
			Road::Do => self.ask(command),
			Road::Look(looking) => {
				let command = Arc::new(command);
				self.look(looking, command.clone());
				self.line.say(Ask::Look(command));
			}
			Road::Leave(looking) => {
				let of = match looking {
					Looking::Code(of) => Some(Looking::InCode(of)),
					_ => None,
				};
				let mut looks = self.looks.borrow_mut();
				looks.retain(|(it, _)| *it != looking && Some(*it) != of);
				drop(looks);
				self.line.say(Ask::Look(Arc::new(command)));
			}
			Road::Now => {
				self.line.say(Ask::Look(Arc::new(command)));
			}
			Road::Bring => {
				spawn_local(async move {
					match spawn_blocking(move || bring(command)).await {
						Ok(Ok(command)) => self.ask(command),
						Ok(Err(updates)) => updates.into_iter().for_each(|it| self.tell(it)),
						Err(_) => {}
					}
				});
				return;
			}
			Road::OnlyThere => return self.tell(Update::Failed(Failure::OnlyThere)),
			Road::Here => {
				match command {
					Command::WatchReleases(releases) => {
						let updates = self.updates.clone();
						let orders = releases.watch(self.alone.get(), move |update| match update {
							Some(update) => updates.try_send(update).is_ok(),
							None => !updates.is_closed(),
						});
						*self.releases.borrow_mut() = Some(orders);
					}
					Command::UpdateNow => self.order_releases(Order::Now),
					_ => {}
				}
				return;
			}
		}
		self.hurry.notify_one();
	}

	/// Only the last of each kind, and the oldest first.
	fn look(&self, looking: Looking, command: Arc<Command>) {
		let mut looks = self.looks.borrow_mut();
		looks.retain(|(it, _)| *it != looking);
		looks.push((looking, command));
		let is_task = |(it, _): &(Looking, _)| matches!(it, Looking::Task(_));
		if looks.iter().filter(|it| is_task(it)).count() > TASKS_KEPT
			&& let Some(oldest) = looks.iter().position(is_task)
		{
			looks.remove(oldest);
		}
	}

	fn ask(&self, command: Command) {
		let command = Arc::new(command);
		let mut asked = self.asked.borrow_mut();
		let number = match asked.add(command.clone()) {
			Ok(number) => number,
			Err(why) => return self.tell(Update::Failed(Failure::NotArrived(why))),
		};
		// Before it is sent: from then on, only the other one knows whether it was done.
		if let Err(error) = asked.keep() {
			self.tell(Update::Failed(StoreError::from(error).into()));
		}
		self.line.say(doing(&asked, number, command.clone()));
		drop(asked);
		self.show_said(&command);
	}

	/// What the person says is on screen at once, wherever the other computer is.
	fn show_said(&self, command: &Command) {
		match command {
			Command::Say { task, .. } => self.tell_conversation(Talking::Task(*task)),
			Command::SayOfHarness { project, .. } => {
				self.tell_conversation(Talking::Harness(*project));
			}
			Command::Bot(BotCommand::Say { bot, .. }) => self.tell_talk(*bot),
			_ => {}
		}
	}

	fn tell_conversation(&self, of: Talking) {
		let Some(mut now) = self.conversations.borrow().get(&of).cloned() else {
			return;
		};
		for (_, command) in self.asked.borrow().all() {
			let text = match (&**command, of) {
				(Command::Say { task, text }, Talking::Task(it)) if *task == it => text.clone(),
				(Command::SayOfHarness { project, text }, Talking::Harness(it))
					if *project == it =>
				{
					text.clone()
				}
				_ => continue,
			};
			let said = Arc::new(Entry::Person { text });
			Arc::make_mut(&mut now).entries.push(said);
		}
		self.tell(match of {
			Talking::Task(task) => Update::Conversation(task, now),
			Talking::Harness(project) => Update::HarnessTalk(project, now),
		});
	}

	fn tell_talk(&self, bot: BotId) {
		let Some(mut said) = self.talks.borrow().get(&bot).cloned() else {
			return;
		};
		for (_, command) in self.asked.borrow().all() {
			if let Command::Bot(BotCommand::Say { bot: it, text, .. }) = &**command
				&& *it == bot
			{
				let what = What::Person {
					text: text.clone(),
					chosen: false,
				};
				let at = SystemTime::now();
				said.push(Arc::new(Said { at, what }));
			}
		}
		self.tell(Update::Talk(bot, Arc::new(Talk { said })));
	}

	fn look_for(&self, want: Want, wait: Duration, then: impl FnOnce(Got) + Send + 'static) {
		let line = self.line.clone();
		spawn_blocking(move || {
			if let Some(got) = line.want(want, wait) {
				then(got);
			}
		});
	}

	fn hear(self: &Rc<Self>, tell: Tell) -> io::Result<()> {
		match tell {
			Tell::Done(number) => {
				let arrived = self.asked.borrow_mut().arrived(number);
				self.arrived.notify_one();
				// What came of it the first time may be on screen already, and then it was there twice.
				if let Some(command) = arrived
					&& number < self.fresh.get()
				{
					self.show_said(&command);
				}
			}
			Tell::News(news) => self.news(news)?,
			Tell::Screen(id, change) => {
				if let Some(here) = self.terminals.borrow().get(&id) {
					here.changes.send(change).ok();
				}
			}
			Tell::Sight(id, sight, hands) => {
				if let Some(here) = self.pages.borrow().get(&id) {
					here.page.told(*sight, hands);
				}
			}
			Tell::Copied(id, text) => {
				if let Some(here) = self.pages.borrow().get(&id) {
					here.page.copied(text);
				}
			}
			Tell::Picture(id, picture) => {
				if let Some(here) = self.pages.borrow().get(&id) {
					here.pictures.send(picture).ok();
				}
			}
			Tell::Got(number, got) => self.line.got(number, got),
			Tell::TakenOut => {
				self.taken_out.set(true);
				return Err(io::ErrorKind::ConnectionAborted.into());
			}
		}
		Ok(())
	}

	fn news(self: &Rc<Self>, news: News) -> io::Result<()> {
		match news {
			News::Plain(Update::Place(_) | Update::Drafts(_) | Update::TaskDrafts(_))
				if self.greeted.get() => {}
			// Its program is not this one.
			News::Plain(Update::Release(_) | Update::Newer(_)) => {}
			News::Plain(update) => {
				if let Update::Settings(settings) = &update {
					self.alone.set(Some(settings.update_alone));
					self.order_releases(Order::Alone(settings.update_alone));
				}
				self.tell(update);
			}
			News::Conversation(of, change) => {
				let mut conversations = self.conversations.borrow_mut();
				let now = change.after(conversations.get(&of).map(|before| &**before))?;
				conversations.insert(of, Arc::new(now));
				drop(conversations);
				self.tell_conversation(of);
			}
			News::Talk(bot, change) => {
				let mut talks = self.talks.borrow_mut();
				let said = change.after(talks.get(&bot).map_or(&[][..], |before| before))?;
				talks.insert(bot, said);
				drop(talks);
				self.tell_talk(bot);
			}
			News::Bot(bot, mut inside, browser) => {
				let control = browser.as_ref().map(|browser| browser.control);
				let page = self.page_here(Whose::Bot(bot), browser.map(|browser| browser.page));
				Arc::make_mut(&mut inside).browser = page.zip(control).map(|(page, control)| {
					let mut browser = bots::Browser::new(page);
					browser.control = control;
					browser
				});
				self.tell(Update::Bot(bot, inside));
			}
			News::Terminals(task, sessions) => self.show_terminals(task, sessions),
			News::Web(task, web) => self.show_web(task, web),
		}
		Ok(())
	}

	fn show_terminals(&self, task: TaskId, sessions: Vec<SessionThere>) {
		let mut terminals = self.terminals.borrow_mut();
		terminals.retain(|id, here| {
			let is_it =
				|it: &SessionThere| matches!(it.stage, StageThere::Open(open) if open == *id);
			here.task != task || sessions.iter().any(is_it)
		});
		let sessions = sessions.into_iter().map(|there| Session {
			id: there.id,
			name: there.name,
			number: there.number,
			stage: match there.stage {
				StageThere::Opening => Stage::Opening,
				StageThere::Failed(halt) => Stage::Failed(halt),
				StageThere::Open(id) => {
					let here = terminals
						.entry(id)
						.or_insert_with(|| TerminalHere::new(task, id, self.line.clone()));
					if !here.greeted {
						here.there.say_again();
						here.greeted = true;
					}
					Stage::Open(Opened {
						terminal: here.terminal.clone(),
						screens: here.screens.clone(),
					})
				}
			},
		});
		let sessions = sessions.collect();
		self.tell(Update::Terminals(task, sessions));
	}

	/// The one that stands here for that one, and no other of the same.
	fn page_here(&self, of: Whose, there: Option<PageThere>) -> Option<Arc<Page>> {
		let mut pages = self.pages.borrow_mut();
		pages.retain(|id, here| here.of != of || there.is_some_and(|there| there.id == *id));
		let there = there?;
		let here = pages
			.entry(there.id)
			.or_insert_with(|| PageHere::new(of, there, self.line.clone(), self.updates.clone()));
		if !here.greeted {
			here.way.say_again();
			here.greeted = true;
		}
		Some(here.page.clone())
	}

	fn show_web(&self, task: TaskId, web: WebThere) {
		let page = self.page_here(Whose::Task(task), web.page);
		let web = Web {
			runs: web.runs,
			stage: web.stage,
			page,
		};
		self.tell(Update::Web(task, Arc::new(web)));
	}
}

fn doing(asked: &Asked, number: u64, command: Arc<Command>) -> Ask {
	Ask::Do {
		number,
		settled: asked.settled(),
		command,
	}
}

/// Reads in this computer what the person brings from it. What goes wrong is told as the engine does.
fn bring(command: Command) -> Result<Command, Vec<Update>> {
	match command {
		Command::TakePhoto(Dropped::File(path)) => {
			let bytes = background::lighten(&path).map_err(|it| vec![Update::Failed(it)])?;
			Ok(Command::TakePhoto(Dropped::Picture {
				name: "photo".into(),
				bytes: bytes.into(),
			}))
		}
		Command::Reach(Reach::Copy {
			beside,
			ticket,
			what: Dropped::File(path),
		}) => match read_whole(&path, BIGGEST) {
			Ok(what) => Ok(Command::Reach(Reach::Copy {
				beside,
				ticket,
				what,
			})),
			Err(failure) => Err(copy_failed(ticket, failure)),
		},
		whole => Ok(whole),
	}
}

fn copy_failed(ticket: u64, failure: CopyFailure) -> Vec<Update> {
	let nothing = Reached::Copied {
		ticket,
		brought: None,
	};
	vec![Update::Reached(nothing), Update::Failed(failure.into())]
}

/// Ends when the computer comes back from sleeping, and then the connection is surely gone: the clock
/// of the wall goes on while it sleeps, and the other one doesn't.
async fn slept() {
	loop {
		let (wall, steady) = (SystemTime::now(), Instant::now());
		sleep(Duration::from_secs(1)).await;
		let gone = wall.elapsed().unwrap_or_default();
		if gone > steady.elapsed() + Duration::from_secs(5) {
			return;
		}
	}
}
