//! Where the devices come in.
//!
//! Who calls says first who it is, with something that only a paired device can make; anyone else is
//! hung up on without a word. Only while the person is adding a device there is somebody else to
//! answer: the command and the page that bring it, and who proves that it has the code.

use std::{
	collections::{HashMap, HashSet, VecDeque},
	fmt, io,
	net::{IpAddr, SocketAddr},
	sync::{Arc, Mutex, MutexGuard, PoisonError},
	thread,
	time::{Duration, Instant},
};

use ring::hmac;
use tokio::{
	io::{AsyncReadExt, AsyncWriteExt},
	net::{TcpListener, TcpStream},
	sync::{Semaphore, mpsc, watch},
	task::{AbortHandle, LocalSet},
	time::{sleep, timeout},
};
use tokio_rustls::{LazyConfigAcceptor, TlsAcceptor, rustls::server::Acceptor, server::TlsStream};

use super::{
	addresses::Listen,
	identity::{Identity, Print},
	page::{self, Way, Words},
	pair::{self, Between, Code, Guest, Host, PairError},
	tls,
};

/// The first port that is tried. What is there is asked for by nobody who doesn't know it.
const PORTS: std::ops::Range<u16> = 47916..47936;
/// How long someone has to say who it is.
const SOON: Duration = Duration::from_secs(10);
/// How many can be saying it at once.
const MOST_UNKNOWN: usize = 32;
/// How often the addresses of the computer are looked at, which change when it goes to another network.
const LOOK: Duration = Duration::from_secs(5);
const KNOCKS_KEPT: usize = 4096;

/// What a paired device says first.
const KNOCK: u8 = 1;
const KNOCK_LENGTH: usize = 16 + 32;
/// How TLS begins, and how a browser does without it.
const TLS: u8 = 0x16;
const GET: u8 = b'G';

/// A device that can come in.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Paired {
	pub print: Print,
	/// What it proves to have before it is answered.
	pub knock: [u8; 32],
}

impl fmt::Debug for Paired {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_tuple("Paired").field(&self.print).finish()
	}
}

/// What happens at the door.
#[derive(Debug)]
pub(crate) enum Event {
	/// Where it can be found now, the best first. None while there is nowhere to listen.
	At(Vec<SocketAddr>),
	/// A new device, which can already come in.
	New { paired: Paired, name: String },
	/// The code is of no use any more, and why.
	CodeEnded(CodeEnd),
	/// A device came in. It is out when what is given closes, or its stream does.
	In(Print, Box<TlsStream<TcpStream>>, watch::Receiver<bool>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeEnd {
	Late,
	/// It was tried too many times.
	Tried,
}

struct Waiting {
	code: Code,
	until: Instant,
	tries: u8,
	words: Arc<Words>,
}

struct Shared {
	me: Arc<Identity>,
	/// How this computer is called.
	name: String,
	listen: Listen,
	devices: Mutex<HashMap<Print, Known>>,
	waiting: Mutex<Option<Waiting>>,
	at: Mutex<Vec<SocketAddr>>,
	tell: Box<dyn Fn(Event) + Send + Sync>,
}

struct Known {
	paired: Paired,
	/// It closes when the device is taken out.
	out: watch::Sender<bool>,
	/// The last knocks, which work once: who repeats one saw it go by.
	knocks: VecDeque<[u8; 16]>,
	heard: HashSet<[u8; 16]>,
}

impl Known {
	fn new(paired: Paired) -> Self {
		Self {
			paired,
			out: watch::Sender::new(false),
			knocks: VecDeque::new(),
			heard: HashSet::new(),
		}
	}

	fn is_it(&mut self, number: [u8; 16], proof: &[u8]) -> bool {
		let key = hmac::Key::new(hmac::HMAC_SHA256, &self.paired.knock);
		if hmac::verify(&key, &number, proof).is_err() || !self.heard.insert(number) {
			return false;
		}
		self.knocks.push_back(number);
		if self.knocks.len() > KNOCKS_KEPT
			&& let Some(old) = self.knocks.pop_front()
		{
			self.heard.remove(&old);
		}
		true
	}
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The door, open in a thread of its own until it is dropped.
pub(crate) struct Door {
	shared: Arc<Shared>,
	open: Option<mpsc::Sender<()>>,
	thread: Option<thread::JoinHandle<()>>,
}

impl Door {
	/// Opens it. `port` is the one of other times, so that the devices find it again.
	pub(crate) fn open(
		me: Arc<Identity>,
		name: String,
		listen: Listen,
		port: Option<u16>,
		devices: Vec<Paired>,
		tell: impl Fn(Event) + Send + Sync + 'static,
	) -> io::Result<Self> {
		let devices = devices
			.into_iter()
			.map(|paired| (paired.print, Known::new(paired)))
			.collect();
		let shared = Arc::new(Shared {
			me,
			name,
			listen,
			devices: Mutex::new(devices),
			waiting: Mutex::default(),
			at: Mutex::default(),
			tell: Box::new(tell),
		});
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_all()
			.build()?;
		let (open, mut closed) = mpsc::channel(1);
		let thread = thread::Builder::new().name("link door".into()).spawn({
			let shared = shared.clone();
			move || {
				let inside = LocalSet::new();
				runtime.block_on(inside.run_until(async {
					tokio::select! {
						() = listen_all(shared, port) => {}
						_ = closed.recv() => {}
					}
				}));
			}
		})?;
		Ok(Self {
			shared,
			open: Some(open),
			thread: Some(thread),
		})
	}

	/// From now on, and for a while, a device can come with the code that is given.
	pub(crate) fn wait_for_device(&self, words: Arc<Words>) -> (Code, Instant) {
		let (code, until) = (Code::new(), Instant::now() + pair::LASTS);
		*lock(&self.shared.waiting) = Some(Waiting {
			code,
			until,
			tries: pair::TRIES,
			words,
		});
		(code, until)
	}

	pub(crate) fn stop_waiting(&self) {
		lock(&self.shared.waiting).take();
	}

	/// What has to be copied in the other computer, which knows this one by its key.
	pub(crate) fn command(&self, system: &str, address: SocketAddr, code: Code) -> String {
		let pin = self.shared.me.print().pin();
		format!("curl -fsSk --pinnedpubkey {pin} https://{address}/{system} | sh -s {code}")
	}

	/// The key of that device is worth nothing from now on, and it is out if it was in.
	pub(crate) fn forget(&self, device: Print) {
		if let Some(known) = lock(&self.shared.devices).remove(&device) {
			known.out.send_replace(true);
		}
	}
}

impl Drop for Door {
	fn drop(&mut self) {
		for known in lock(&self.shared.devices).values() {
			known.out.send_replace(true);
		}
		self.open.take();
		if let Some(thread) = self.thread.take() {
			thread.join().ok();
		}
	}
}

/// Listens in each address that the computer has, as they come and go.
async fn listen_all(shared: Arc<Shared>, mut port: Option<u16>) {
	struct Listening(AbortHandle);
	impl Drop for Listening {
		fn drop(&mut self) {
			self.0.abort();
		}
	}
	let unknown = Arc::new(Semaphore::new(MOST_UNKNOWN));
	let mut open: HashMap<IpAddr, (u16, Listening)> = HashMap::new();
	let mut told = None;
	loop {
		let wanted = shared.listen.addresses();
		open.retain(|address, (_, listening)| {
			wanted.contains(address) && !listening.0.is_finished()
		});
		for address in &wanted {
			if open.contains_key(address) {
				continue;
			}
			// All are in the same one: the devices remember it with the address of each network.
			let ports = port.map_or(PORTS, |port| port..port.saturating_add(1));
			for try_port in ports {
				let Ok(listener) = TcpListener::bind((*address, try_port)).await else {
					continue;
				};
				let Ok(at) = listener.local_addr() else {
					continue;
				};
				port = Some(at.port());
				let taking = take_all(shared.clone(), listener, at, unknown.clone());
				let listening = Listening(tokio::task::spawn_local(taking).abort_handle());
				open.insert(*address, (at.port(), listening));
				break;
			}
		}
		let at: Vec<SocketAddr> = wanted
			.iter()
			.filter_map(|address| Some(SocketAddr::new(*address, open.get(address)?.0)))
			.collect();
		lock(&shared.at).clone_from(&at);
		if told.as_ref() != Some(&at) {
			(shared.tell)(Event::At(at.clone()));
			told = Some(at);
		}
		for _ in 0..LOOK.as_secs() {
			sleep(Duration::from_secs(1)).await;
			shared.check_the_time();
		}
	}
}

async fn take_all(
	shared: Arc<Shared>,
	listener: TcpListener,
	at: SocketAddr,
	unknown: Arc<Semaphore>,
) {
	loop {
		let Ok(permit) = unknown.clone().acquire_owned().await else {
			return;
		};
		let (stream, from) = match listener.accept().await {
			Ok(accepted) => accepted,
			// There may be no files left, or the network is gone; the address is looked at again.
			Err(_) => {
				sleep(Duration::from_millis(200)).await;
				continue;
			}
		};
		if !shared.listen.takes(from.ip()) {
			continue;
		}
		let shared = shared.clone();
		tokio::task::spawn_local(async move {
			// Whatever goes wrong here, who called hears nothing of it.
			timeout(SOON, shared.greet(stream, at)).await.ok();
			drop(permit);
		});
	}
}

impl Shared {
	/// Ends the code when its time is over, for who looks at it.
	fn check_the_time(&self) {
		let mut waiting = lock(&self.waiting);
		if waiting
			.take_if(|waiting| waiting.until <= Instant::now())
			.is_some()
		{
			drop(waiting);
			(self.tell)(Event::CodeEnded(CodeEnd::Late));
		}
	}

	fn words(&self) -> Option<Arc<Words>> {
		let waiting = lock(&self.waiting);
		let waiting = waiting.as_ref().filter(|it| it.until > Instant::now())?;
		Some(waiting.words.clone())
	}

	/// The code, for one try of it, which counts even if nothing comes of it.
	fn one_try(&self) -> Option<Code> {
		let mut waiting = lock(&self.waiting);
		let it = waiting.as_mut().filter(|it| it.until > Instant::now())?;
		it.tries = it.tries.checked_sub(1)?;
		Some(it.code)
	}

	/// The last try was not it either.
	fn end_if_tried(&self) {
		let mut waiting = lock(&self.waiting);
		if waiting.take_if(|waiting| waiting.tries == 0).is_some() {
			drop(waiting);
			(self.tell)(Event::CodeEnded(CodeEnd::Tried));
		}
	}

	/// Takes the code for who proved to have it. Only one can.
	fn use_up(&self, code: Code) -> bool {
		lock(&self.waiting)
			.take_if(|waiting| waiting.code == code)
			.is_some()
	}

	async fn greet(&self, mut stream: TcpStream, at: SocketAddr) -> io::Result<()> {
		stream.set_nodelay(true)?;
		let mut first = [0];
		stream.peek(&mut first).await?;
		match first[0] {
			KNOCK => self.let_in(stream).await,
			TLS => {
				if let Some(words) = self.words() {
					self.meet(stream, at, &words).await?;
				}
				Ok(())
			}
			GET => match self.words() {
				Some(words) => {
					let print = self.me.print();
					page::serve(&mut stream, Way::Open, at, print, &words).await
				}
				None => Ok(()),
			},
			_ => Ok(()),
		}
	}

	/// A device that is paired, if it is one.
	async fn let_in(&self, mut stream: TcpStream) -> io::Result<()> {
		let mut said = [0; 1 + KNOCK_LENGTH];
		stream.read_exact(&mut said).await?;
		let (number, proof) = said[1..].split_at(16);
		let number = number.try_into().expect("they are 16");
		let found = lock(&self.devices)
			.values_mut()
			.find_map(|known| known.is_it(number, proof).then_some(known.paired.print));
		let Some(device) = found else {
			return Ok(());
		};
		let config = tls::to_computer(&self.me, Some(device));
		let stream = TlsAcceptor::from(config).accept(stream).await?;
		// It can have been taken out in the meantime.
		let out = lock(&self.devices)
			.get(&device)
			.map(|known| known.out.subscribe());
		if let Some(out) = out {
			(self.tell)(Event::In(device, Box::new(stream), out));
		}
		Ok(())
	}

	/// Somebody new, while the person adds a device.
	async fn meet(&self, stream: TcpStream, at: SocketAddr, words: &Words) -> io::Result<()> {
		let hello = LazyConfigAcceptor::new(Acceptor::default(), stream).await?;
		let pairs = hello
			.client_hello()
			.alpn()
			.is_some_and(|mut inside| inside.any(|name| name == tls::PAIR));
		if !pairs {
			let mut stream = hello.into_stream(tls::to_curl(&self.me)).await?;
			return page::serve(&mut stream, Way::Sure, at, self.me.print(), words).await;
		}
		let mut stream = hello.into_stream(tls::to_computer(&self.me, None)).await?;
		let Some(between) = between(&stream, self.me.print()) else {
			return Ok(());
		};
		let Some(code) = self.one_try() else {
			return Ok(());
		};
		let take = || self.use_up(code);
		let met = pair::answer(&mut stream, &between, code, take).await;
		if met.is_err() {
			self.end_if_tried();
		}
		let knock = match met {
			Ok(shared) => shared.knock,
			Err(PairError::NotTheCode | PairError::Lost) => return Ok(()),
		};
		let paired = Paired {
			print: between.device,
			knock,
		};
		// If it is lost here, the code is spent and nobody came in: the person asks for another.
		let guest: Guest = pair::hear(&mut stream).await?;
		let old = lock(&self.devices).insert(paired.print, Known::new(paired.clone()));
		if let Some(old) = old {
			old.out.send_replace(true);
		}
		(self.tell)(Event::New {
			paired,
			name: guest.name,
		});
		let host = Host {
			name: self.name.clone(),
			addresses: lock(&self.at).clone(),
		};
		pair::tell(&mut stream, &host).await?;
		stream.shutdown().await
	}
}

fn between(stream: &TlsStream<TcpStream>, computer: Print) -> Option<Between> {
	let (_, connection) = stream.get_ref();
	Some(Between {
		connection: connection
			.export_keying_material([0; 32], b"EXPORTER-astreo-pair", None)
			.ok()?,
		computer,
		device: Print::of(connection.peer_certificates()?.first()?)?,
	})
}

/// What a device says first, for the computer that knows it.
pub(super) fn knock(key: &[u8; 32]) -> [u8; 1 + KNOCK_LENGTH] {
	let mut number = [0; 16];
	getrandom::fill(&mut number).expect("the system gives random numbers");
	let proof = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), &number);
	let mut said = [KNOCK; 1 + KNOCK_LENGTH];
	said[1..17].copy_from_slice(&number);
	said[17..].copy_from_slice(proof.as_ref());
	said
}
