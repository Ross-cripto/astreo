//! What the computer that has the projects does for each device that is in: it hears what it asks for
//! and tells it all there is, as to the window it has here.

use std::{
	cell::{Cell, RefCell},
	collections::HashMap,
	fs::File,
	io::{self, Read, Seek, SeekFrom},
	mem::{self, Discriminant},
	net::SocketAddr,
	path::{Path, PathBuf},
	rc::Rc,
	sync::{Arc, Mutex, PoisonError, Weak},
	time::Duration,
};

use async_channel::{Receiver, WeakSender};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use tokio::{
	io::{AsyncRead, AsyncWrite},
	sync::{Notify, watch},
	task::{AbortHandle, spawn_blocking, spawn_local},
	time::{sleep, timeout},
};

use super::{
	LinkCommand,
	asked::Once,
	folders::Folders,
	identity::Print,
	pair,
	screens::ScreenChange,
	talk::{
		Ask, BrowserThere, ConversationThere, Got, Grown, Hello, Live, News, PROTOCOL,
		SessionThere, Talking, Tell, Want, WebThere, Whose, new_run, read, write, write_short,
	},
	wire::{self, Lane, Out, Parcel},
};
use crate::{
	BotId, Command, Conversation, Failure, TaskId, Update,
	background::is_photo,
	bots::Said,
	browser::{Act as PageAct, Answer, Hands, Page, Sight},
	clients::Viewer,
	engine::Message,
	reach::{CopyFailure, Dropped, Reach, Reached},
	terminal::{Screen, Session, Stage, Terminal},
	web::WebStage,
};

const SOON: Duration = Duration::from_secs(8);
/// What a device that is taken out has to hear why.
const GOODBYE: Duration = Duration::from_secs(1);
/// How much of a file goes in each answer.
const PART: u64 = 8 * 1024 * 1024;
/// How many pictures of something go ahead of who looks at it.
const AHEAD: usize = 3;

/// What the visits have in common.
pub(super) struct Hosting {
	engine: WeakSender<Message>,
	/// Where Astreo keeps what is its own.
	folder: PathBuf,
	/// Where the pictures are that the engine tells of by their path, and nothing else.
	pictures: Vec<PathBuf>,
	run: u64,
	at: Mutex<Vec<SocketAddr>>,
}

impl Hosting {
	pub(super) fn new(
		engine: WeakSender<Message>,
		folder: PathBuf,
		pictures: Vec<PathBuf>,
	) -> Self {
		Self {
			engine,
			folder,
			pictures,
			run: new_run(),
			at: Mutex::default(),
		}
	}

	/// Where the devices can find this computer from now on.
	pub(super) fn is_at(&self, addresses: Vec<SocketAddr>) {
		*self.at.lock().unwrap_or_else(PoisonError::into_inner) = addresses;
	}

	fn at(&self) -> Vec<SocketAddr> {
		let at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
		at.clone()
	}

	fn picture(&self, path: &Path) -> Option<Vec<u8>> {
		let real = path.canonicalize().ok()?;
		let mut folders = self.pictures.iter();
		let inside = folders
			.any(|folder| (folder.canonicalize()).is_ok_and(|folder| real.starts_with(folder)))
			|| (self.folder.canonicalize()).is_ok_and(|folder| is_photo(&real, &folder));
		inside.then(|| std::fs::read(real).ok()).flatten()
	}
}

/// Something to say to a device.
enum Saying {
	Tell(Tell),
	News(Update),
	Screen(u64, Arc<Screen>),
	Sight(u64, Box<Sight>, Hands),
	Picture(u64, Arc<str>),
}

/// What was told in this connection, for what only says what changed.
#[derive(Default)]
struct Told {
	conversations: HashMap<Talking, Arc<Conversation>>,
	talks: HashMap<BotId, Vec<Arc<Said>>>,
	screens: HashMap<u64, Arc<Screen>>,
}

#[derive(PartialEq)]
enum Key {
	News(Discriminant<Update>, i64, u8),
	Sight(u64),
}

impl Parcel for Saying {
	type Memory = Told;
	type Key = Key;

	fn lane(&self) -> Lane {
		match self {
			Self::News(
				Update::Changes(..)
				| Update::Code(..)
				| Update::Reached(Reached::Files(..) | Reached::Lately(_) | Reached::Closed(_)),
			) => Lane::Long,
			Self::Tell(Tell::Done(_)) => Lane::Heard,
			Self::Tell(Tell::Got(_, Some(Got::File(_)))) => Lane::Files,
			Self::Tell(_) | Self::News(_) => Lane::Talk,
			Self::Screen(..) | Self::Sight(..) => Lane::Live,
			Self::Picture(..) => Lane::Pictures,
		}
	}

	fn key(&self) -> Option<Key> {
		match self {
			Self::News(update) => key(update),
			Self::Sight(page, ..) => Some(Key::Sight(*page)),
			Self::Tell(_) | Self::Screen(..) | Self::Picture(..) => None,
		}
	}

	fn pack(self, told: &mut Told) -> Option<Vec<u8>> {
		match self {
			Self::Tell(tell) => write(&tell),
			Self::News(update) => write(&Tell::News(travelling(update, told))),
			Self::Screen(terminal, screen) => {
				let before = told.screens.insert(terminal, screen.clone());
				let change = ScreenChange::since(before.as_deref(), &screen);
				write_short(&Tell::Screen(terminal, change))
			}
			Self::Sight(page, sight, hands) => write(&Tell::Sight(page, sight, hands)),
			Self::Picture(page, picture) => {
				let bytes = BASE64_STANDARD.decode(&*picture).ok()?;
				write_short(&Tell::Picture(page, bytes))
			}
		}
		.ok()
	}
}

/// Which others of the same kind it takes the place of. Without a default: whoever adds something to
/// tell says here whether the last one is enough.
fn key(update: &Update) -> Option<Key> {
	let (of, which) = match update {
		Update::World(_)
		| Update::Settings(_)
		| Update::Memory(_)
		| Update::Computer(_)
		| Update::Agents(_)
		| Update::Board(_)
		| Update::Writers(_)
		| Update::Available(_)
		| Update::Accounts(_)
		| Update::Harnesses(_)
		| Update::Release(_)
		| Update::Newer(_)
		| Update::Inbox(_)
		| Update::Linking(_)
		| Update::There(_)
		| Update::Keys(_) => (0, 0),
		Update::Conversation(task, _)
		| Update::Changes(task, _)
		| Update::Desk(task, _)
		| Update::Review(task, _)
		| Update::Web(task, _)
		| Update::Pull(task, _)
		| Update::Terminals(task, _) => (task.0, 0),
		Update::Bot(bot, _) | Update::Talk(bot, _) => (bot.0, 0),
		Update::TasksPage(project, _)
		| Update::HarnessTalk(project, _)
		| Update::Helping(project, _)
		| Update::Bases(project, _) => (project.0, 0),
		Update::Summary(project, summary) => (project.0, summary.period as u8),
		Update::Usage(usage) => (0, usage.period as u8),
		Update::Place(_)
		| Update::Reached(_)
		| Update::Code(..)
		| Update::Failed(_)
		| Update::Added(_)
		| Update::Started(_)
		| Update::Adding(_)
		| Update::Heard(_)
		| Update::Drafts(_)
		| Update::TaskDrafts(_) => return None,
	};
	Some(Key::News(mem::discriminant(update), of, which))
}

fn travelling(update: Update, told: &mut Told) -> News {
	let mut talking = |of, now: Arc<Conversation>| {
		let before = told.conversations.insert(of, now.clone());
		News::Conversation(of, ConversationThere::since(before.as_deref(), &now))
	};
	match update {
		Update::Conversation(task, now) => talking(Talking::Task(task), now),
		Update::HarnessTalk(project, now) => talking(Talking::Harness(project), now),
		Update::Talk(bot, now) => {
			let before = told.talks.insert(bot, now.said.clone()).unwrap_or_default();
			News::Talk(bot, Grown::since(&before, &now.said))
		}
		Update::Bot(bot, inside) => {
			let browser = inside.browser.as_ref().map(BrowserThere::of);
			News::Bot(bot, inside, browser)
		}
		Update::Web(task, web) => News::Web(task, WebThere::of(&web)),
		Update::Terminals(task, sessions) => {
			News::Terminals(task, sessions.iter().map(SessionThere::of).collect())
		}
		plain => News::Plain(plain),
	}
}

/// Attends one until it is gone, the engine is, or the person takes it out. `device` is nobody's for
/// the window of this computer, when its engine runs without one.
pub(super) async fn attend(
	mut stream: impl AsyncRead + AsyncWrite + Unpin,
	hosting: Arc<Hosting>,
	device: Option<Print>,
	mut out: watch::Receiver<bool>,
) -> io::Result<()> {
	let meeting = async {
		pair::tell(&mut stream, &Hello::of(hosting.run, hosting.at())).await?;
		pair::hear::<Hello>(&mut stream).await
	};
	let hello = timeout(SOON, meeting).await??;
	// It knows too, and says so to the person.
	if hello.protocol != PROTOCOL {
		return Ok(());
	}
	let (updates, told) = async_channel::unbounded();
	let visit = Rc::new(Visit {
		viewer: Viewer::new(),
		is_device: device.is_some(),
		hosting,
		run: hello.run,
		out: Out::default(),
		taken_out: out.clone(),
		terminals: RefCell::default(),
		pages: RefCell::default(),
	});
	visit.to_engine(Message::Enter(visit.viewer, device, updates))?;
	let (from, to) = tokio::io::split(stream);
	let ended = tokio::select! {
		ended = visit.out.send(to) => ended,
		ended = wire::hear(from, |bytes| visit.clone().hear(read(&bytes)?)) => ended,
		() = async {
			visit.listen(told).await;
			// The engine doesn't tell it anything else, and it has to hear why.
			if visit.is_taken_out() {
				std::future::pending::<()>().await;
			}
		} => Ok(()),
		() = async {
			if out.wait_for(|out| *out).await.is_ok() {
				visit.out.clear();
				visit.out.put(Saying::Tell(Tell::TakenOut));
				sleep(GOODBYE).await;
			}
		} => Ok(()),
	};
	visit.leave();
	ended
}

struct Visit {
	viewer: Viewer,
	/// And not a window of this computer.
	is_device: bool,
	hosting: Arc<Hosting>,
	/// Of the device.
	run: u64,
	out: Out<Saying>,
	/// From then on nothing of what it asks is done, and nothing else is told.
	taken_out: watch::Receiver<bool>,
	terminals: RefCell<HashMap<u64, Shown<Terminal>>>,
	pages: RefCell<HashMap<u64, Shown<Page>>>,
}

/// Something alive that the device can look at. It is not kept alive from here.
struct Shown<T> {
	of: Whose,
	what: Weak<T>,
	/// Of a page, where its code is.
	folder: PathBuf,
	room: Rc<Room>,
	_follows: Follows,
}

/// How many more pictures can go before the device says that it has the ones of before.
struct Room {
	free: Cell<usize>,
	/// A page that the device doesn't show is not sent to it.
	shown: Cell<bool>,
	bell: Notify,
}

impl Room {
	fn new() -> Rc<Self> {
		Rc::new(Self {
			free: Cell::new(AHEAD),
			shown: Cell::default(),
			bell: Notify::new(),
		})
	}

	fn take(&self) {
		self.free.set(self.free.get() - 1);
	}

	fn give(&self) {
		self.free.set(AHEAD.min(self.free.get() + 1));
		self.bell.notify_one();
	}
}

/// A task that ends with who started it.
struct Follows(AbortHandle);

impl Drop for Follows {
	fn drop(&mut self) {
		self.0.abort();
	}
}

impl Visit {
	fn to_engine(&self, message: Message) -> io::Result<()> {
		let engine = self.hosting.engine.upgrade();
		engine
			.and_then(|engine| engine.try_send(message).ok())
			.ok_or_else(|| io::ErrorKind::BrokenPipe.into())
	}

	fn is_taken_out(&self) -> bool {
		*self.taken_out.borrow()
	}

	fn leave(&self) {
		for page in self.pages.take().into_values() {
			if let Some(page) = page.what.upgrade() {
				page.left_by(self.viewer);
			}
		}
		self.terminals.take();
		// Without an engine there is nobody to leave.
		self.to_engine(Message::Leave(self.viewer)).ok();
	}

	fn hear(self: Rc<Self>, ask: Ask) -> io::Result<()> {
		if self.is_taken_out() {
			return Ok(());
		}
		match ask {
			Ask::Do {
				number,
				settled,
				command,
			} => {
				if self.is_device && is_for_this_computer(&command) {
					let no = Update::Failed(Failure::OnlyThere);
					self.out.put(Saying::News(no));
					self.out.put(Saying::Tell(Tell::Done(number)));
					return Ok(());
				}
				let once = Once {
					run: self.run,
					number,
					settled,
				};
				let command = Arc::unwrap_or_clone(command);
				self.to_engine(Message::Ask(self.viewer, command, Some(once)))?;
			}
			Ask::Look(command) => {
				if !(self.is_device && is_for_this_computer(&command)) {
					let command = Arc::unwrap_or_clone(command);
					self.to_engine(Message::Ask(self.viewer, command, None))?;
				}
			}
			Ask::Terminal(id, act) => {
				if let Some(terminal) = alive(&self.terminals, id) {
					terminal.act_as(self.viewer, act);
				}
			}
			Ask::Page(id, act) => {
				if let PageAct::Show(shown) = act
					&& let Some(page) = self.pages.borrow().get(&id)
				{
					page.room.shown.set(shown);
					page.room.bell.notify_one();
				}
				if let Some(page) = alive(&self.pages, id) {
					page.act_as(self.viewer, act);
				}
			}
			Ask::Files(id, files) => {
				if let Some(page) = alive(&self.pages, id) {
					let giving = page.clone();
					let giving = spawn_blocking(move || giving.given(files));
					spawn_local(async move {
						if let Ok(Err(error)) = giving.await {
							let failure = CopyFailure::from(error).into();
							self.out.put(Saying::News(Update::Failed(failure)));
							page.act_as(self.viewer, PageAct::Answer(Answer::No));
						}
					});
				}
			}
			Ask::Want(number, want) => {
				let looking = self.look_for(want);
				spawn_local(async move {
					let got = spawn_blocking(looking).await.ok().flatten();
					self.out.put(Saying::Tell(Tell::Got(number, got)));
				});
			}
			Ask::Seen(live) => {
				let (terminals, pages) = (self.terminals.borrow(), self.pages.borrow());
				let room = match live {
					Live::Screen(id) => terminals.get(&id).map(|shown| &shown.room),
					Live::Picture(id) => pages.get(&id).map(|shown| &shown.room),
				};
				if let Some(room) = room {
					room.give();
				}
			}
		}
		Ok(())
	}

	/// What finds out something that the device waits for. It waits too, so it is not run here.
	fn look_for(&self, want: Want) -> Box<dyn FnOnce() -> Option<Got> + Send> {
		match want {
			Want::SelectedText(id) => {
				let terminal = alive(&self.terminals, id);
				Box::new(move || terminal?.selected_text().map(Got::Text))
			}
			Want::Pick(id, at) => {
				let page = alive(&self.pages, id);
				let pages = self.pages.borrow();
				let folder = pages.get(&id).map(|page| page.folder.clone());
				Box::new(move || {
					let pointed = page?.pick(at, &folder?)?;
					Some(Got::Pointed(Box::new(pointed)))
				})
			}
			Want::Download(id, download, from) => {
				let page = alive(&self.pages, id);
				Box::new(move || {
					let mut file = File::open(page?.downloaded_file(&download).ok()?).ok()?;
					file.seek(SeekFrom::Start(from)).ok()?;
					let mut part = Vec::new();
					file.take(PART).read_to_end(&mut part).ok()?;
					Some(Got::File(part))
				})
			}
			Want::Picture(path) => {
				let hosting = self.hosting.clone();
				Box::new(move || hosting.picture(&path).map(Got::File))
			}
			Want::Folders(at) => Box::new(move || Folders::of(at).ok().map(Got::Folders)),
		}
	}

	async fn listen(self: &Rc<Self>, updates: Receiver<Update>) {
		while let Ok(update) = updates.recv().await {
			if self.is_taken_out() {
				return;
			}
			match &update {
				Update::Terminals(task, sessions) => self.look_at_terminals(*task, sessions),
				Update::Web(task, web) => {
					let folder = match &web.stage {
						WebStage::On(served) => Some(&served.folder),
						_ => None,
					};
					self.look_at_page(Whose::Task(*task), web.page.as_ref(), folder);
				}
				Update::Bot(bot, inside) => {
					let page = inside.browser.as_ref().map(|browser| &browser.page);
					self.look_at_page(Whose::Bot(*bot), page, None);
				}
				_ => {}
			}
			self.out.put(match update {
				Update::Heard(number) => Saying::Tell(Tell::Done(number)),
				news => Saying::News(news),
			});
		}
	}

	fn look_at_terminals(self: &Rc<Self>, task: TaskId, sessions: &[Session]) {
		let opened = sessions.iter().filter_map(|session| match &session.stage {
			Stage::Open(opened) => Some((opened.terminal.id(), &opened.terminal)),
			Stage::Opening | Stage::Failed(_) => None,
		});
		let opened: HashMap<u64, &Arc<Terminal>> = opened.collect();
		let mut terminals = self.terminals.borrow_mut();
		terminals.retain(|id, shown| shown.of != Whose::Task(task) || opened.contains_key(id));
		for (id, terminal) in opened {
			terminals.entry(id).or_insert_with(|| {
				let room = Room::new();
				let following = self
					.clone()
					.follow_terminal(id, terminal.watch(), room.clone());
				Shown {
					of: Whose::Task(task),
					what: Arc::downgrade(terminal),
					folder: PathBuf::new(),
					room,
					_follows: Follows(spawn_local(following).abort_handle()),
				}
			});
		}
	}

	async fn follow_terminal(
		self: Rc<Self>,
		id: u64,
		screens: Receiver<Arc<Screen>>,
		room: Rc<Room>,
	) {
		loop {
			while room.free.get() == 0 {
				room.bell.notified().await;
			}
			let Ok(screen) = screens.recv().await else {
				return;
			};
			room.take();
			self.out.put(Saying::Screen(id, screen));
		}
	}

	/// `folder` is where the code of the page is, once it is known.
	fn look_at_page(self: &Rc<Self>, of: Whose, now: Option<&Arc<Page>>, folder: Option<&PathBuf>) {
		let mut pages = self.pages.borrow_mut();
		pages.retain(|id, shown| shown.of != of || now.is_some_and(|page| page.id() == *id));
		if let Some(page) = now {
			let shown = pages.entry(page.id()).or_insert_with(|| {
				let room = Room::new();
				let following =
					self.clone()
						.follow_page(page.id(), Arc::downgrade(page), room.clone());
				Shown {
					of,
					what: Arc::downgrade(page),
					folder: PathBuf::new(),
					room,
					_follows: Follows(spawn_local(following).abort_handle()),
				}
			});
			if let Some(folder) = folder {
				shown.folder.clone_from(folder);
			}
		}
	}

	async fn follow_page(self: Rc<Self>, id: u64, page: Weak<Page>, room: Rc<Room>) {
		let Some(news) = page.upgrade().map(|page| page.watch()) else {
			return;
		};
		let (mut told, mut number) = (None, 0);
		while let Some(page) = page.upgrade() {
			let now = (page.sight(), page.hands());
			if told.as_ref() != Some(&now) {
				let (sight, hands) = now.clone();
				self.out.put(Saying::Sight(id, Box::new(sight), hands));
				told = Some(now);
			}
			if let Some(copied) = page.take_copied_as(self.viewer) {
				self.out.put(Saying::Tell(Tell::Copied(id, copied)));
			}
			if room.shown.get()
				&& room.free.get() > 0
				&& let Some(raw) = page.raw_after(number)
			{
				number = raw.number;
				room.take();
				self.out.put(Saying::Picture(id, raw.picture));
			}
			drop(page);
			tokio::select! {
				new = news.recv() => if new.is_err() {
					return;
				},
				() = room.bell.notified() => {}
			}
		}
	}
}

/// What only who is at this computer does: its window in a device doesn't ask for it, and somebody who
/// has the key of one could.
fn is_for_this_computer(command: &Command) -> bool {
	matches!(
		command,
		Command::Connect(_)
			| Command::SignIn(_)
			| Command::TakePhoto(Dropped::File(_))
			| Command::Reach(Reach::Copy {
				what: Dropped::File(_),
				..
			})
			| Command::Link(LinkCommand::Add(_) | LinkCommand::LetIn | LinkCommand::Stop)
	)
}

fn alive<T>(all: &RefCell<HashMap<u64, Shown<T>>>, id: u64) -> Option<Arc<T>> {
	all.borrow().get(&id)?.what.upgrade()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{link::Words, reach::Beside};
	use tokio::task::LocalSet;

	#[tokio::test(flavor = "current_thread")]
	async fn that_it_was_heard_goes_before_what_came_of_it() {
		let (here, there) = tokio::io::duplex(1024);
		let out = Out::default();
		let said = || Saying::News(Update::Conversation(TaskId(1), Arc::default()));
		out.put(said());
		out.put(Saying::Tell(Tell::Done(1)));
		out.put(said());
		let mut is_done = Vec::new();
		let heard = wire::hear(there, |bytes| {
			is_done.push(matches!(read(&bytes)?, Tell::Done(1)));
			match is_done.len() {
				2 => Err(io::ErrorKind::Other.into()),
				_ => Ok(()),
			}
		});
		tokio::select! {
			sent = out.send(here) => panic!("{sent:?}"),
			_ = heard => {}
		}
		assert_eq!(is_done, [true, false]);
	}

	#[test]
	fn a_device_does_not_do_what_is_for_who_is_at_the_computer() {
		let (engine, messages) = async_channel::unbounded();
		let hosting = Hosting::new(engine.downgrade(), PathBuf::new(), Vec::new());
		let key = || Dropped::File("link.key".into());
		let asked = [
			Command::UndoClose(TaskId(1)),
			Command::Reach(Reach::Copy {
				beside: Beside::Task(TaskId(1)),
				ticket: 1,
				what: key(),
			}),
			Command::TakePhoto(key()),
			Command::Link(LinkCommand::Add(Words::default())),
			Command::Link(LinkCommand::Stop),
		];
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_all()
			.build()
			.unwrap();
		let mut told = 0;
		runtime.block_on(LocalSet::new().run_until(async {
			let (mut device, stream) = tokio::io::duplex(1024 * 1024);
			let (_out, is_out) = watch::channel(false);
			let print = Some(Print::from_bytes(&[1; 32]).unwrap());
			spawn_local(attend(stream, Arc::new(hosting), print, is_out));
			pair::hear::<Hello>(&mut device).await.unwrap();
			let hello = Hello::of(1, Vec::new());
			pair::tell(&mut device, &hello).await.unwrap();
			let out = Out::default();
			for (number, command) in (1..).zip(asked) {
				out.put(Ask::Do {
					number,
					settled: 1,
					command: command.into(),
				});
			}
			let (from, to) = tokio::io::split(device);
			let heard = wire::hear(from, |bytes| match read(&bytes)? {
				Tell::News(News::Plain(Update::Failed(Failure::OnlyThere))) => {
					told += 1;
					if told == 4 {
						return Err(io::ErrorKind::Other.into());
					}
					Ok(())
				}
				_ => Ok(()),
			});
			tokio::select! {
				_ = out.send(to) => {}
				_ = heard => {}
			}
		}));
		assert_eq!(told, 4);
		let asked = std::iter::from_fn(|| messages.try_recv().ok());
		let asked = asked.filter_map(|message| match message {
			Message::Ask(_, command, _) => Some(command),
			_ => None,
		});
		assert_eq!(asked.collect::<Vec<_>>(), [Command::UndoClose(TaskId(1))]);
	}

	#[test]
	fn only_the_pictures_that_were_told_of_can_be_asked_for() {
		let folder = tempfile::tempdir().unwrap();
		let brought = folder.path().join("brought");
		std::fs::create_dir(&brought).unwrap();
		std::fs::write(brought.join("one.png"), "one").unwrap();
		std::fs::write(folder.path().join("link.key"), "secret").unwrap();
		std::fs::write(folder.path().join("background-1.jpg"), "photo").unwrap();
		std::os::unix::fs::symlink(folder.path(), brought.join("out")).unwrap();
		let (engine, _messages) = async_channel::unbounded();
		let hosting = Hosting::new(
			engine.downgrade(),
			folder.path().into(),
			vec![brought.clone()],
		);
		let picture = |name: &str| hosting.picture(&brought.join(name));
		assert_eq!(picture("one.png"), Some(b"one".to_vec()));
		assert_eq!(picture("../background-1.jpg"), Some(b"photo".to_vec()));
		assert_eq!(picture("../link.key"), None);
		assert_eq!(picture("out/link.key"), None);
	}
}
