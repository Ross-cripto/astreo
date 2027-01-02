//! Two engines in this same computer and the real connection between them, which the test cuts.

use std::{
	fs, io,
	net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
	path::Path,
	process::Command as Program,
	sync::{
		Arc, Mutex,
		atomic::{AtomicBool, Ordering},
		mpsc,
	},
	thread,
	time::{Duration, Instant},
};

use async_channel::Receiver;
use tempfile::TempDir;

use super::{Connection, Home, LinkCommand, Linking, Listen, There, Waiting, Words, join};
use crate::{
	Agent, AgentRequest, Agents, BotId, Command, Computer, Conversation, Engine, Entry, Failure,
	NewAgent, Place, Source, TaskId, Update, When, World,
	bots::{BotCommand, Browser, Control, Heard, Piece, Scripted, Talk, What},
	browser::{Hands, Page, Sight},
	desk::tests::without_agent,
	engine::{Message, State},
	terminal::{Opened, Screen, Stage, TerminalCommand},
};

const SOON: Duration = Duration::from_secs(30);
/// The first bot there is.
const HELPER: BotId = BotId(1);

/// The way from the device to the computer, which the test closes and opens.
struct Way {
	at: SocketAddr,
	is_closed: Arc<AtomicBool>,
	going: Arc<Mutex<Vec<TcpStream>>>,
}

impl Way {
	fn to(computer: SocketAddr) -> Self {
		let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
		let way = Self {
			at: listener.local_addr().unwrap(),
			is_closed: Arc::default(),
			going: Arc::default(),
		};
		let (is_closed, going) = (way.is_closed.clone(), way.going.clone());
		thread::spawn(move || {
			for from in listener.incoming() {
				let from = from.unwrap();
				if is_closed.load(Ordering::SeqCst) {
					continue;
				}
				let Ok(to) = TcpStream::connect(computer) else {
					continue;
				};
				for (mut from, mut to) in [
					(from.try_clone().unwrap(), to.try_clone().unwrap()),
					(to.try_clone().unwrap(), from.try_clone().unwrap()),
				] {
					thread::spawn(move || {
						io::copy(&mut from, &mut to).ok();
						to.shutdown(Shutdown::Both).ok();
					});
				}
				going.lock().unwrap().extend([from, to]);
			}
		});
		way
	}

	fn close(&self) {
		self.is_closed.store(true, Ordering::SeqCst);
		for stream in self.going.lock().unwrap().drain(..) {
			stream.shutdown(Shutdown::Both).ok();
		}
	}

	fn open(&self) {
		self.is_closed.store(false, Ordering::SeqCst);
	}
}

/// An engine and the last of each thing that it told.
struct Side {
	engine: Engine,
	updates: Receiver<Update>,
	world: Arc<World>,
	conversation: Arc<Conversation>,
	terminal: Option<Opened>,
	browser: Option<Browser>,
	agents: Arc<Agents>,
	talk: Arc<Talk>,
	computer: Arc<Computer>,
	linking: Option<Arc<Linking>>,
	there: Option<Arc<There>>,
	place: Option<Place>,
	failures: Vec<Failure>,
}

impl Side {
	fn new((engine, updates): (Engine, Receiver<Update>)) -> Self {
		Self {
			engine,
			updates,
			world: Arc::default(),
			conversation: Arc::default(),
			terminal: None,
			browser: None,
			agents: Arc::default(),
			talk: Arc::default(),
			computer: Arc::default(),
			linking: None,
			there: None,
			place: None,
			failures: Vec::new(),
		}
	}

	fn until(&mut self, what: &str, is_it: impl Fn(&Self) -> bool) {
		let start = Instant::now();
		while !is_it(self) {
			match self.updates.try_recv() {
				Ok(Update::World(world)) => self.world = world,
				Ok(Update::Conversation(_, it)) => self.conversation = it,
				Ok(Update::Terminals(_, sessions)) => {
					self.terminal = sessions.iter().find_map(|session| match &session.stage {
						Stage::Open(opened) => Some(opened.clone()),
						_ => None,
					});
				}
				Ok(Update::Bot(_, inside)) => self.browser = inside.browser.clone(),
				Ok(Update::Agents(it)) => self.agents = it,
				Ok(Update::Talk(_, it)) => self.talk = it,
				Ok(Update::Computer(it)) => self.computer = it,
				Ok(Update::Linking(it)) => self.linking = it,
				Ok(Update::There(it)) => self.there = Some(it),
				Ok(Update::Place(it)) => self.place = Some(it),
				Ok(Update::Failed(failure)) => self.failures.push(failure),
				Ok(_) => {}
				Err(_) => {
					assert!(start.elapsed() < SOON, "{what} did not come");
					thread::sleep(Duration::from_millis(2));
				}
			}
		}
	}

	fn until_it_is(&mut self, connection: Connection) {
		self.until(&format!("{connection:?}"), |side| {
			(side.there.as_ref()).is_some_and(|it| it.connection == connection)
		});
	}

	fn said(&self) -> Vec<&str> {
		let entries = self.conversation.entries.iter();
		entries
			.filter_map(|entry| match &**entry {
				Entry::Person { text } => text.as_text(),
				_ => None,
			})
			.collect()
	}

	fn until_said(&mut self, all: &[&str]) {
		self.until(&format!("{all:?}"), |side| side.said() == all);
	}

	fn say(&self, text: &str) {
		let task = self.task();
		let text = text.into();
		self.engine.send(Command::Say { task, text });
	}

	fn task(&self) -> TaskId {
		self.world.tasks().next().unwrap().id
	}

	/// The first screen with that.
	fn until_shown(&self, what: &str) -> Arc<Screen> {
		let start = Instant::now();
		let opened = self.terminal.as_ref().unwrap();
		let mut last = String::new();
		loop {
			if let Ok(screen) = opened.screens.try_recv() {
				let lines = screen.lines.iter().map(|line| line.text.trim_end());
				last = lines.collect::<Vec<_>>().join("\n");
				if last.contains(what) {
					return screen;
				}
			}
			assert!(start.elapsed() < SOON, "{last}");
			thread::sleep(Duration::from_millis(2));
		}
	}

	fn run<T: Send + 'static>(&self, apply: impl FnOnce(&mut State) -> T + Send + 'static) -> T {
		let (tell, told) = mpsc::channel();
		let apply = move |state: &mut State| tell.send(apply(state)).unwrap();
		let message = Message::Apply(Box::new(apply));
		self.engine.inbox.try_send(message).ok().unwrap();
		told.recv().unwrap()
	}
}

struct Trip {
	folder: TempDir,
	computer: Side,
	device: Side,
	way: Way,
}

fn open(data: &Path) -> Side {
	let here = Listen::Only(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
	let side = Side::new(Engine::open_at(&data.join("astreo.db"), here).unwrap());
	let data = data.to_owned();
	side.run(move |state| state.places.tools = Some(without_agent(data)));
	side
}

impl Trip {
	/// A computer with a task, and a device that was just added.
	fn new() -> Self {
		let folder = tempfile::tempdir().unwrap();
		let (project, data) = (folder.path().join("shop"), folder.path().join("data"));
		fs::create_dir_all(&project).unwrap();
		fs::create_dir(&data).unwrap();
		fs::write(project.join("hello.txt"), "hello").unwrap();
		let person = ["-c", "user.name=a", "-c", "user.email=a@b"];
		for arguments in [
			&["init", "-q", "-b", "main"][..],
			&["add", "."],
			&["commit", "-qm", "one"],
		] {
			let mut git = Program::new("git");
			git.args(person).args(arguments).current_dir(&project);
			assert!(git.status().unwrap().success());
		}
		let mut computer = open(&data);
		let path = project;
		computer.engine.send(Command::AddProject { path });
		computer.until("the project", |side| !side.world.projects.is_empty());
		let project = computer.world.projects[0].id;
		computer.run(move |state| {
			state.make_task(project, "Cart".into(), Agent::Claude);
		});
		computer.until("the task", |side| side.world.tasks().next().is_some());

		let waiting = add(&mut computer);
		let way = Way::to(waiting.ways[0].address);
		let invitation = waiting.ways[0].invitation.parse().unwrap();
		let mine = folder.path().join("device");
		let mut home = join(&mine, &invitation).unwrap();
		computer.until("the device", |side| {
			matches!(side.linking.as_deref(), Some(Linking::Joined(_)))
		});
		assert_eq!(computer.computer.devices.len(), 1);
		// From now on it can only come by the way of the test.
		let at = way.at;
		computer.run(move |state| state.links.is_only_at(at));
		home.addresses = vec![at];
		home.write(&mine).unwrap();
		let device = Side::new(Engine::of(home, &mine).unwrap());
		Self {
			folder,
			computer,
			device,
			way,
		}
	}
}

fn add(computer: &mut Side) -> Waiting {
	let add = LinkCommand::Add(Words::default());
	computer.engine.send(Command::Link(add));
	computer.until("the code", |side| {
		matches!(side.linking.as_deref(), Some(Linking::Waiting(_)))
	});
	match computer.linking.as_deref() {
		Some(Linking::Waiting(waiting)) => waiting.clone(),
		other => panic!("{other:?}"),
	}
}

#[test]
fn what_is_done_from_a_device_is_done_once_whatever_happens_to_the_connection() {
	let Trip {
		folder,
		mut computer,
		mut device,
		way,
	} = Trip::new();
	// The window knows what it is before anything else.
	let first = device.updates.recv_blocking().unwrap();
	assert!(matches!(first, Update::There(there) if there.connection == Connection::Away));
	device.until_it_is(Connection::On);
	device.until("the world", |side| side.world.tasks().next().is_some());
	assert_eq!(device.world, computer.world);
	computer.until("the device in", |side| {
		side.computer.devices[0].last_seen.is_none()
	});

	let task = device.task();
	device.engine.send(Command::OpenTask(task));
	device.say("one");
	device.until_said(&["one"]);
	computer.until_said(&["one"]);
	device
		.engine
		.send(Command::Terminal(task, TerminalCommand::Open));
	device.until("the terminal", |side| side.terminal.is_some());
	let terminal = device.terminal.clone().unwrap().terminal;
	terminal.text("echo he\"\"re\n");
	device.until_shown("\nhere");

	way.close();
	device.until_it_is(Connection::Away);
	device.say("two");
	device.say("three");
	// It is there at once, without the computer.
	device.until_said(&["one", "two", "three"]);
	computer.say("meanwhile");
	computer.until_said(&["one", "meanwhile"]);
	computer.until("the device gone", |side| {
		side.computer.devices[0].last_seen.is_some()
	});
	terminal.text("echo lo\"\"st\n");
	way.open();
	device.until_it_is(Connection::On);
	let all = ["one", "meanwhile", "two", "three"];
	device.until_said(&all);
	computer.until_said(&all);
	// It is the same terminal, with what it had, and what nobody saw while typing was not typed.
	terminal.text("echo ba\"\"ck\n");
	let screen = device.until_shown("\nback");
	let shown = |what: &str| screen.lines.iter().any(|line| line.text.contains(what));
	assert!(shown("here") && !shown("lost"));
	assert!(Arc::ptr_eq(
		&terminal,
		&device.terminal.as_ref().unwrap().terminal
	));

	// Many cuts, one after the other, lose nothing and do nothing twice.
	let mut all = all.map(String::from).to_vec();
	for number in 0..12 {
		device.say(&number.to_string());
		all.push(number.to_string());
		if number % 3 == 0 {
			way.close();
			way.open();
		}
	}
	let all: Vec<&str> = all.iter().map(String::as_str).collect();
	device.until_said(&all);
	computer.until_said(&all);

	// Taken out, it ends, its key is worth nothing and nobody listens any more.
	let id = computer.computer.devices[0].id;
	computer.engine.send(Command::ForgetDevice(id));
	device.until_it_is(Connection::TakenOut);
	assert_eq!(Home::read(&folder.path().join("device")).unwrap(), None);
	computer.until("nobody", |side| side.computer.devices.is_empty());
	let door = computer.run(|state| state.links.is_open());
	assert!(!door);
}

#[test]
fn each_one_looks_at_its_own() {
	let mut trip = Trip::new();
	trip.device.until_it_is(Connection::On);
	trip.device
		.until("the world", |side| side.world.tasks().next().is_some());
	let (device, computer) = (&mut trip.device, &mut trip.computer);
	// What opens in the screen of the other computer is done there.
	device.engine.send(Command::SignIn(Agent::Claude));
	device.until("a no", |side| !side.failures.is_empty());
	assert_eq!(device.failures, [Failure::OnlyThere]);

	// A folder of the computer is chosen from the device.
	let looking = device.engine.far_folders(Some(trip.folder.path().into()));
	let folders = wait_for(looking).unwrap();
	let names: Vec<_> = folders.inside.iter().map(|it| &*it.name).collect();
	assert_eq!(names, ["data", "device", "shop"]);
	assert!(folders.inside[2].git);
	let path = folders.at.join("device");
	device.engine.send(Command::AddProject { path });
	computer.until("the project", |side| side.world.projects.len() == 2);

	device.engine.send(Command::RememberPlace(Place::Board));
	computer.engine.send(Command::RememberPlace(Place::Today));
	device.say("one");
	computer.until_said(&["one"]);
	let places = computer.run(|state| {
		let places = "SELECT value FROM settings WHERE key LIKE 'last_place%' ORDER BY key";
		let db = state.store.as_ref().unwrap().db();
		let mut places = db.prepare(places).unwrap();
		let places = places.query_map([], |row| row.get::<_, String>(0));
		places.unwrap().collect::<Result<Vec<_>, _>>().unwrap()
	});
	assert_eq!(places, [r#""today""#, r#""board""#]);
	// What was of one is not told to the other.
	assert_eq!((device.place, computer.place), (None, None));
}

#[test]
fn the_browser_of_a_bot_is_used_from_the_device() {
	let mut trip = Trip::new();
	trip.device.until_it_is(Connection::On);
	let (device, computer) = (&mut trip.device, &mut trip.computer);
	computer.engine.send(Command::Bot(BotCommand::Helper {
		name: "Helper".into(),
		purpose: "Helps".into(),
		hello: "Hello".into(),
	}));
	device.until("the bot", |side| side.world.bot(HELPER).is_some());

	let sight = Sight {
		address: "https://shop.example/pay".into(),
		..Sight::default()
	};
	let page = Page::still(&[], 1.5, Hands::Bot, sight);
	let set = |computer: &Side, browser: Option<Browser>| {
		computer.run(|state| state.change_inside(HELPER, |inside| inside.browser = browser));
	};
	set(computer, Some(Browser::new(page.clone())));
	device.until("the address", |side| {
		let browser = side.browser.as_ref();
		browser.is_some_and(|it| it.page.sight().address == "https://shop.example/pay")
	});
	let far = device.browser.clone().unwrap();
	assert_eq!((far.control, far.page.scale()), (Control::Bot, 1.5));

	let give = |control| {
		Command::Bot(BotCommand::Control {
			bot: HELPER,
			control,
		})
	};
	device.engine.send(give(Control::Person));
	device.until("the control", |side| {
		let browser = side.browser.as_ref();
		browser.is_some_and(|it| it.control == Control::Person && it.page.hands() == Hands::Person)
	});
	assert_eq!(page.hands(), Hands::Person);
	// It is the same page, and the window doesn't begin again with it.
	let now = device.browser.clone().unwrap();
	assert!(Arc::ptr_eq(&now.page, &far.page));

	set(computer, None);
	device.until("the end of it", |side| side.browser.is_none());
}

#[test]
fn the_agents_for_one_job_are_used_from_the_device() {
	let mut trip = Trip::new();
	trip.device.until_it_is(Connection::On);
	let (device, computer) = (&mut trip.device, &mut trip.computer);
	// Nothing looks at the folders of who runs the tests.
	computer.run(|state| {
		state.know_agents();
		state.data.agents.home = None;
	});
	let ask = |device: &Side, request| device.engine.send(Command::Agents(request));
	ask(device, AgentRequest::Open);
	device.until("the market", |side| !side.agents.market.is_empty());
	let listing = device.agents.market[0].clone();
	ask(device, AgentRequest::Add(listing.key.clone()));
	device.until("the agent", |side| side.agents.mine.len() == 1);
	assert_eq!(device.agents.mine[0].title, listing.title);

	device.engine.send(Command::Bot(BotCommand::Helper {
		name: "Helper".into(),
		purpose: "Helps".into(),
		hello: "Hello".into(),
	}));
	device.until("the bot", |side| side.world.bot(HELPER).is_some());
	device.engine.send(Command::Bot(BotCommand::Open(HELPER)));
	let wanted = Piece::NewAgent { changes: None };
	device.engine.send(Command::Bot(BotCommand::NewAgent {
		bot: HELPER,
		changes: None,
		hello: "What for?".into(),
	}));
	device.until("what it is for", |side| {
		let last = side.talk.said.last().map(|said| &said.what);
		matches!(last, Some(What::Bot { pieces }) if *pieces[0] == wanted)
	});
	let proposed = NewAgent {
		changes: None,
		name: "Dates".into(),
		line: "Looks at the dates".into(),
		face: listing.face,
		instructions: "Look at the dates.".into(),
		writes: false,
		when: When::AfterEach,
	};
	let turns = [
		vec![Heard::Question {
			options: vec!["Yes".into(), "No".into()],
			power: None,
			job: None,
			bot: None,
			agent: Some(proposed.clone()),
		}],
		vec![Heard::Text("Done.".into())],
	];
	let (mind, _turns) = Scripted::new(turns, Duration::ZERO);
	computer.engine.set_mind(Arc::new(mind));
	device.engine.send(Command::Bot(BotCommand::Say {
		bot: HELPER,
		text: "The dates".into(),
	}));
	let asked = |side: &Side| match &side.talk.said.last()?.what {
		What::Bot { pieces } => match &**pieces.last()? {
			Piece::Question(asked) => Some(asked.clone()),
			_ => None,
		},
		What::Person { .. } => None,
	};
	device.until("the proposal", |side| asked(side).is_some());
	let question = asked(device).unwrap();
	assert_eq!(question.agent, Some(proposed));
	device.engine.send(Command::Bot(BotCommand::Answer {
		bot: HELPER,
		question: question.id,
		answer: "Yes".into(),
		job: None,
	}));
	device.until("it with the others", |side| side.agents.mine.len() == 2);
	assert_eq!(device.agents.mine[1].source, Source::Made);
	assert!(device.agents.helper_makes);
}

fn wait_for<T>(what: impl Future<Output = T>) -> T {
	tokio::runtime::Builder::new_current_thread()
		.build()
		.unwrap()
		.block_on(what)
}

#[test]
fn a_device_takes_itself_out() {
	let mut trip = Trip::new();
	trip.device.until_it_is(Connection::On);
	(trip.device.engine).send(Command::Link(LinkCommand::Leave));
	trip.device.until_it_is(Connection::TakenOut);
	trip.computer
		.until("nobody", |side| side.computer.devices.is_empty());
	let home = Home::read(&trip.folder.path().join("device")).unwrap();
	assert_eq!(home, None);
}

#[test]
fn a_window_of_this_computer_works_with_the_engine_that_has_none() {
	let folder = tempfile::tempdir().unwrap();
	let socket = folder.path().join("socket");
	assert!(Engine::beside(&socket).is_err());
	// One that died left it there.
	drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
	// A program that another test starts at that moment has a copy of it until it runs.
	let asked = Instant::now();
	while Engine::beside(&socket).is_ok() {
		assert!(asked.elapsed() < Duration::from_secs(5), "it still answers");
		thread::sleep(Duration::from_millis(10));
	}

	let mut computer = open(folder.path());
	computer.engine.let_windows_in(&socket).unwrap();
	let mode = std::os::unix::fs::MetadataExt::mode(&fs::metadata(&socket).unwrap());
	assert_eq!(mode & 0o777, 0o600);
	let mut window = Side::new(Engine::beside(&socket).unwrap());
	window.until_it_is(Connection::On);
	assert!(window.there.as_ref().unwrap().here);
	let path = folder.path().to_owned();
	window.engine.send(Command::AddProject { path });
	computer.until("the project", |side| side.world.projects.len() == 1);
	window.until("the project", |side| side.world.projects.len() == 1);
	// It is no device: nobody is listening for others.
	assert!(!computer.run(|state| state.links.is_open()));

	drop(computer);
	window.until_it_is(Connection::Away);
	assert!(Engine::beside(&socket).is_err());
}

#[test]
fn two_that_do_not_understand_each_other_say_which_one_is_old() {
	use super::{pair, talk::Hello, tls};
	use tokio::net::TcpListener;

	let trip = Trip::new();
	let home = Home::read(&trip.folder.path().join("device")).unwrap();
	drop(trip.device);
	// A computer that only says its version, with the key that the device knows.
	let me = super::identity::Identity::open(&trip.folder.path().join("data")).unwrap();
	let device = super::identity::Identity::open(&trip.folder.path().join("device")).unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	let listener = runtime
		.block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
		.unwrap();
	let mut home = home.unwrap();
	home.addresses = vec![listener.local_addr().unwrap()];
	let (versions, says) = mpsc::channel();
	thread::spawn(move || {
		runtime.block_on(async {
			for version in says {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut knock = [0; 49];
				tokio::io::AsyncReadExt::read_exact(&mut stream, &mut knock)
					.await
					.unwrap();
				let config = tls::to_computer(&me, Some(device.print()));
				let accepting = tokio_rustls::TlsAcceptor::from(config).accept(stream);
				let mut stream = accepting.await.unwrap();
				let hello = Hello {
					protocol: version,
					..Hello::of(7, Vec::new())
				};
				pair::tell(&mut stream, &hello).await.unwrap();
				pair::hear::<Hello>(&mut stream).await.unwrap();
			}
		});
	});
	for (version, which) in [(99, Connection::UpdateThis), (0, Connection::UpdateThat)] {
		versions.send(version).unwrap();
		let folder = trip.folder.path().join("device");
		let mut device = Side::new(Engine::of(home.clone(), &folder).unwrap());
		device.until_it_is(which);
	}
}
