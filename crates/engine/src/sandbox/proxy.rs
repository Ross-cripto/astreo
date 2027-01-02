//! The only way out of a wall: a proxy of our own that knows the names it may reach.
//!
//! The name is resolved here, once, and the connection goes to the address that was checked: a name
//! that changes its answer between the check and the connection gains nothing.

use std::{
	collections::{HashMap, HashSet},
	io::{self, BufRead, BufReader, Cursor, Read, Write},
	net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
	sync::{
		Arc, Mutex, MutexGuard, PoisonError, RwLock,
		atomic::{AtomicBool, AtomicU64, Ordering},
	},
	thread::{self, JoinHandle},
	time::Duration,
};

use async_channel::{Receiver, Sender};

use super::{
	hosts::{HostRule, Target, is_outside},
	keys::{Keys, Trust},
	system,
	tls::{Hello, read_hello},
};

/// Something that the task asked to reach and the wall did not open.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Refusal {
	/// Only letters, digits, dots and hyphens, or an address: it can be shown as it is.
	pub host: String,
	pub port: u16,
	pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
	/// It isn't in the list. The only one that the person can change, by allowing the host.
	NotAllowed,
	/// An address instead of a name: nobody can tell what is there.
	Address,
	/// The name leads to this computer or its network, or to a service here that isn't the task's.
	Inside,
	/// What goes through the connection isn't for that host, or doesn't say for which one it is.
	Disguised,
}

type Resolve = dyn Fn(&str, u16) -> io::Result<Vec<SocketAddr>> + Send + Sync;
pub(super) type OwnServer = dyn Fn(u16) -> Option<TcpStream> + Send + Sync;

/// How the proxy reaches what it opens.
pub(super) struct Ways {
	pub resolve: Box<Resolve>,
	pub is_outside: fn(IpAddr) -> bool,
	/// Connects to that port of this computer if who listens there is of this very task.
	pub own_server: Box<OwnServer>,
	/// Who says that a host is who it says, in the connections that are opened for the keys.
	pub trust: Trust,
}

impl Ways {
	pub(super) fn real(own_server: Box<OwnServer>) -> Self {
		let resolve = |host: &str, port: u16| Ok((host, port).to_socket_addrs()?.collect());
		Self {
			resolve: Box::new(resolve),
			is_outside,
			own_server,
			trust: Trust::of_this_computer(),
		}
	}
}

/// Each connection takes two files of the app, which has a limit for all it does.
const MOST_CONNECTIONS: usize = 256;
const MOST_REFUSALS: usize = 1000;
const LONGEST_HEAD: usize = 64 * 1024;
const MOST_HEADERS: usize = 128;
/// Where a task asks for what it lacks. It is a name that nobody can have out there.
pub(super) const OWN_NAME: &str = "astreo.internal";
const CONNECT_TIME: Duration = Duration::from_secs(8);
/// How long a connection stays with one side gone and the other silent.
const IDLE: Duration = Duration::from_secs(30);

pub(super) struct Proxy {
	shared: Arc<Shared>,
	door: Arc<TcpListener>,
	accepting: Option<JoinHandle<()>>,
}

struct Shared {
	ways: Ways,
	rules: RwLock<Vec<HostRule>>,
	keys: Keys,
	open: Mutex<HashMap<u64, Connection>>,
	next: AtomicU64,
	closed: AtomicBool,
	refusals: Sender<Refusal>,
	told: Mutex<HashSet<Refusal>>,
}

struct Connection {
	client: Arc<TcpStream>,
	server: Option<Arc<TcpStream>>,
	/// `None` while it isn't known, and for the servers of the task.
	host: Option<(String, u16)>,
}

impl Proxy {
	pub(super) fn open(
		door: TcpListener,
		rules: Vec<HostRule>,
		ways: Ways,
		keys: Keys,
	) -> io::Result<(Self, Receiver<Refusal>)> {
		let (refusals, told) = async_channel::bounded(MOST_REFUSALS);
		let shared = Arc::new(Shared {
			ways,
			rules: RwLock::new(rules),
			keys,
			open: Mutex::default(),
			next: AtomicU64::new(0),
			closed: AtomicBool::new(false),
			refusals,
			told: Mutex::default(),
		});
		let door = Arc::new(door);
		let accepting = thread::Builder::new().name("wall door".into()).spawn({
			let (shared, door) = (shared.clone(), door.clone());
			move || shared.accept_all(&door)
		})?;
		Ok((
			Self {
				shared,
				door,
				accepting: Some(accepting),
			},
			told,
		))
	}

	/// Changes the list. What is open to a host that is no longer in it, closes.
	pub(super) fn set_rules(&self, rules: Vec<HostRule>) {
		*self
			.shared
			.rules
			.write()
			.unwrap_or_else(PoisonError::into_inner) = rules;
		lock(&self.shared.told).clear();
		for connection in lock(&self.shared.open).values() {
			if let Some((host, port)) = &connection.host
				&& self.shared.rule_for(host, *port).is_none()
			{
				connection.close();
			}
		}
	}

	/// Takes the keys that there are now. What is open to a host that has others, closes.
	pub(super) fn renew_keys(&self) -> io::Result<()> {
		let changed = self.shared.keys.renew()?;
		for connection in lock(&self.shared.open).values() {
			if let Some((host, 443)) = &connection.host
				&& changed.contains(host)
			{
				connection.close();
			}
		}
		Ok(())
	}

	pub(super) fn keys(&self) -> &Keys {
		&self.shared.keys
	}

	pub(super) fn rules(&self) -> Vec<HostRule> {
		self.shared
			.rules
			.read()
			.unwrap_or_else(PoisonError::into_inner)
			.clone()
	}
}

impl Drop for Proxy {
	fn drop(&mut self) {
		self.shared.closed.store(true, Ordering::SeqCst);
		for connection in lock(&self.shared.open).values() {
			connection.close();
		}
		if let Some(accepting) = self.accepting.take() {
			// More than once, because without files left nobody can knock.
			while !accepting.is_finished() {
				system::wake(&self.door);
				thread::sleep(Duration::from_millis(5));
			}
			// It panics only if the thread did, and there is nothing to add to that.
			let _ = accepting.join();
		}
	}
}

impl Connection {
	fn close(&self) {
		end(&self.client, Shutdown::Both);
		if let Some(server) = &self.server {
			end(server, Shutdown::Both);
		}
	}
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a request ends without what it asked for.
enum No {
	Refused(Refusal),
	Malformed,
	Unreachable(String),
	Busy,
	/// Nobody is left to answer to.
	Gone,
}

impl From<io::Error> for No {
	fn from(_: io::Error) -> Self {
		Self::Gone
	}
}

fn refused(host: String, port: u16, why: Why) -> No {
	No::Refused(Refusal { host, port, why })
}

impl Shared {
	fn accept_all(self: Arc<Self>, door: &TcpListener) {
		loop {
			let client = door.accept();
			if self.closed.load(Ordering::SeqCst) {
				return;
			}
			let Ok((client, _)) = client else {
				// Out of files: they come back when other connections end.
				thread::sleep(Duration::from_millis(50));
				continue;
			};
			let client = Arc::new(client);
			let Some(visit) = Visit::enter(&self, client.clone()) else {
				answer_no(&client, &No::Busy);
				continue;
			};
			// If there is no thread for it, the connection closes here with its visit.
			let _ = thread::Builder::new()
				.name("wall proxy".into())
				.spawn(move || visit.attend());
		}
	}

	fn rule_for(&self, host: &str, port: u16) -> Option<HostRule> {
		let rules = self.rules.read().unwrap_or_else(PoisonError::into_inner);
		let rule = rules.iter().find(|rule| rule.allows(host, port)).cloned();
		// Who gives a key for a host lets it be reached.
		rule.or_else(|| {
			host.parse()
				.ok()
				.filter(|_| port == 443 && self.keys.has(host))
		})
	}

	fn tell(&self, refusal: &Refusal) {
		let mut told = lock(&self.told);
		// A task that asks for a thousand names is not asking: the person is not going to read them.
		if told.len() < MOST_REFUSALS && told.insert(refusal.clone()) {
			let _ = self.refusals.try_send(refusal.clone());
		}
	}
}

/// One connection of the task, from when it arrives until it ends.
struct Visit {
	shared: Arc<Shared>,
	id: u64,
	client: Arc<TcpStream>,
}

impl Drop for Visit {
	fn drop(&mut self) {
		if let Some(connection) = lock(&self.shared.open).remove(&self.id) {
			connection.close();
		}
	}
}

impl Visit {
	fn enter(shared: &Arc<Shared>, client: Arc<TcpStream>) -> Option<Self> {
		let mut open = lock(&shared.open);
		if open.len() >= MOST_CONNECTIONS || shared.closed.load(Ordering::SeqCst) {
			return None;
		}
		let id = shared.next.fetch_add(1, Ordering::Relaxed);
		open.insert(
			id,
			Connection {
				client: client.clone(),
				server: None,
				host: None,
			},
		);
		Some(Self {
			shared: shared.clone(),
			id,
			client,
		})
	}

	fn attend(self) {
		let result = prepare(&self.client).map_err(No::from).and_then(|()| {
			let head = Head::read(&self.client)?;
			if head.method == "CONNECT" {
				self.tunnel(head)
			} else {
				self.forward(head)
			}
		});
		if let Err(no) = result {
			if let No::Refused(refusal) = &no {
				self.shared.tell(refusal);
			}
			answer_no(&self.client, &no);
		}
	}

	/// Notes where the connection goes, so that it closes with the wall or when its host is taken away.
	fn attach(&self, server: TcpStream, host: Option<(String, u16)>) -> Result<Arc<TcpStream>, No> {
		prepare(&server)?;
		let server = Arc::new(server);
		let mut open = lock(&self.shared.open);
		// The list could change while the connection was being made.
		let still_open = !self.shared.closed.load(Ordering::SeqCst)
			&& host
				.as_ref()
				.is_none_or(|(host, port)| self.shared.rule_for(host, *port).is_some());
		let connection = open
			.get_mut(&self.id)
			.filter(|_| still_open)
			.ok_or(No::Gone)?;
		connection.server = Some(server.clone());
		connection.host = host;
		Ok(server)
	}

	fn connect_outside(&self, host: &str, port: u16) -> Result<TcpStream, No> {
		let unreachable = || No::Unreachable(format!("{host}:{port}"));
		let found = (self.shared.ways.resolve)(host, port).map_err(|_| unreachable())?;
		if found.is_empty() {
			return Err(unreachable());
		}
		let mut outside = found
			.into_iter()
			.filter(|address| (self.shared.ways.is_outside)(address.ip()))
			.peekable();
		if outside.peek().is_none() {
			return Err(refused(host.to_owned(), port, Why::Inside));
		}
		outside
			.take(4)
			.find_map(|address| TcpStream::connect_timeout(&address, CONNECT_TIME).ok())
			.ok_or_else(unreachable)
	}

	fn connect_own(&self, host: String, port: u16) -> Result<Arc<TcpStream>, No> {
		let server =
			(self.shared.ways.own_server)(port).ok_or_else(|| refused(host, port, Why::Inside))?;
		self.attach(server, None)
	}

	fn tunnel(&self, head: Head) -> Result<(), No> {
		let established = |client: &TcpStream| {
			let mut client = client;
			client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
		};
		match Target::read(&head.target, None).ok_or(No::Malformed)? {
			Target::Address(host, port) => Err(refused(host, port, Why::Address)),
			Target::Loopback(host, port) => {
				let server = self.connect_own(host, port)?;
				established(&self.client)?;
				(&*server).write_all(&head.rest)?;
				join(&self.client, &server);
				Ok(())
			}
			Target::Name(host, port) => {
				let rule = self
					.shared
					.rule_for(&host, port)
					.ok_or_else(|| refused(host.clone(), port, Why::NotAllowed))?;
				let server = self.connect_outside(&host, port)?;
				let server = self.attach(server, Some((host.clone(), port)))?;
				established(&self.client)?;
				let mut first = head.rest;
				let says_its_name = port == 443 || !rule.names_port();
				if says_its_name && !self.asks_for(&host, &mut first)? {
					self.shared.tell(&Refusal {
						host,
						port,
						why: Why::Disguised,
					});
					return Ok(());
				}
				if port == 443 && self.shared.keys.has(&host) {
					// What goes wrong is told to the task in there, or there is nobody left to tell.
					let _ = (self.shared.keys).attend(&host, first, &self.client, &server);
					return Ok(());
				}
				(&*server).write_all(&first)?;
				join(&self.client, &server);
				Ok(())
			}
		}
	}

	/// Reads the first message of the tunnel, and whether it is for that host.
	fn asks_for(&self, host: &str, first: &mut Vec<u8>) -> io::Result<bool> {
		let mut buffer = [0; 4096];
		loop {
			match read_hello(first) {
				Hello::For(name) => return Ok(name.strip_suffix('.').unwrap_or(&name) == host),
				Hello::Unknown => return Ok(false),
				Hello::Unfinished => {}
			}
			match (&*self.client).read(&mut buffer)? {
				0 => return Err(io::ErrorKind::UnexpectedEof.into()),
				count => first.extend_from_slice(&buffer[..count]),
			}
		}
	}

	/// A request without TLS. It goes alone in its connection: who answers in an address can serve many
	/// sites, and a second request could be for another one.
	fn forward(&self, head: Head) -> Result<(), No> {
		let (authority, path) = split_address(&head.target).ok_or(No::Malformed)?;
		let body = head.body()?;
		let (server, own) = match Target::read(authority, Some(80)).ok_or(No::Malformed)? {
			Target::Address(host, port) => return Err(refused(host, port, Why::Address)),
			Target::Loopback(host, port) => (self.connect_own(host, port)?, true),
			Target::Name(host, _) if host == OWN_NAME => {
				let said = self.shared.keys.ask(&path);
				let (status, text) = match said.ok_or(No::Unreachable(host))? {
					Ok(text) => ("202 Accepted", text),
					Err(text) => ("400 Bad Request", text),
				};
				answer(&self.client, status, text);
				return Ok(());
			}
			Target::Name(host, port) => {
				if self.shared.rule_for(&host, port).is_none() {
					return Err(refused(host, port, Why::NotAllowed));
				}
				let server = self.connect_outside(&host, port)?;
				(self.attach(server, Some((host, port)))?, false)
			}
		};
		let upgrades = own && head.has("upgrade");
		(&*server).write_all(&head.for_server(authority, &path, upgrades))?;
		if upgrades {
			(&*server).write_all(&head.rest)?;
			join(&self.client, &server);
		} else {
			exchange(&self.client, &server, |client| {
				let mut client = BufReader::new(Cursor::new(&head.rest).chain(client));
				send_body(&mut client, &server, body)?;
				// What comes after is thrown away, but when the task leaves has to be known.
				io::copy(&mut client, &mut io::sink()).map(drop)
			});
		}
		Ok(())
	}
}

/// Makes the connection ready for [`join`].
pub(super) fn prepare(stream: &TcpStream) -> io::Result<()> {
	// Without this each small message waits for the one before. Not having it is only slower.
	let _ = stream.set_nodelay(true);
	stream.set_read_timeout(Some(IDLE))
}

fn end(stream: &TcpStream, how: Shutdown) {
	// It fails only when the other side left first.
	let _ = stream.shutdown(how);
}

/// Takes what each one says to the other, until both end.
pub(super) fn join(client: &TcpStream, server: &TcpStream) {
	exchange(client, server, |client| send_all(client, server));
}

/// Takes what the server says to the client while `send` does the other way, until both end.
fn exchange(
	client: &TcpStream,
	server: &TcpStream,
	send: impl FnOnce(Patient) -> io::Result<()> + Send,
) {
	let (sent, answered) = (AtomicBool::new(false), AtomicBool::new(false));
	thread::scope(|scope| {
		let sending = thread::Builder::new()
			.name("wall proxy".into())
			.spawn_scoped(scope, || {
				if send(Patient {
					from: client,
					other_ended: &answered,
				})
				.is_err()
				{
					end(server, Shutdown::Both);
				}
				sent.store(true, Ordering::Relaxed);
			});
		if sending.is_err() {
			end(server, Shutdown::Both);
		}
		let (mut from, mut to) = (
			Patient {
				from: server,
				other_ended: &sent,
			},
			client,
		);
		if io::copy(&mut from, &mut to).is_err() {
			end(server, Shutdown::Both);
			end(client, Shutdown::Both);
		}
		end(client, Shutdown::Write);
		answered.store(true, Ordering::Relaxed);
	});
}

fn send_all(mut client: Patient, server: &TcpStream) -> io::Result<()> {
	let mut to = server;
	io::copy(&mut client, &mut to)?;
	end(server, Shutdown::Write);
	Ok(())
}

/// Reads for as long as the other way is alive: silence is normal in a long answer.
struct Patient<'a> {
	from: &'a TcpStream,
	other_ended: &'a AtomicBool,
}

impl Read for Patient<'_> {
	fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
		loop {
			match self.from.read(buffer) {
				Err(error)
					if matches!(
						error.kind(),
						io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
					) =>
				{
					if self.other_ended.load(Ordering::Relaxed) {
						return Ok(0);
					}
				}
				result => return result,
			}
		}
	}
}

#[derive(Clone, Copy)]
enum Body {
	Nothing,
	Length(u64),
	Chunks,
}

fn send_body(client: &mut impl BufRead, server: &TcpStream, body: Body) -> io::Result<()> {
	let mut to = server;
	let mut exactly =
		|client: &mut dyn BufRead, count: u64| match io::copy(&mut client.take(count), &mut to) {
			Ok(copied) if copied == count => Ok(()),
			Ok(_) => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
			Err(error) => Err(error),
		};
	match body {
		Body::Nothing => Ok(()),
		Body::Length(length) => exactly(client, length),
		Body::Chunks => loop {
			let line = short_line(client)?;
			let size = line.split(';').next().unwrap_or_default().trim();
			let digits =
				(1..=15).contains(&size.len()) && size.bytes().all(|byte| byte.is_ascii_hexdigit());
			let size = u64::from_str_radix(size, 16)
				.ok()
				.filter(|_| digits)
				.ok_or(io::ErrorKind::InvalidData)?;
			if size == 0 {
				while !short_line(client)?.is_empty() {}
				return (&*server).write_all(b"0\r\n\r\n");
			}
			(&*server).write_all(format!("{size:x}\r\n").as_bytes())?;
			exactly(client, size)?;
			if !short_line(client)?.is_empty() {
				return Err(io::ErrorKind::InvalidData.into());
			}
			(&*server).write_all(b"\r\n")?;
		},
	}
}

fn short_line(from: &mut impl BufRead) -> io::Result<String> {
	let mut line = Vec::new();
	from.take(4096).read_until(b'\n', &mut line)?;
	let line = line.strip_suffix(b"\n").ok_or(io::ErrorKind::InvalidData)?;
	let line = line.strip_suffix(b"\r").unwrap_or(line);
	String::from_utf8(line.to_vec()).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// `http://host:port/path` in its host and its path.
fn split_address(address: &str) -> Option<(&str, String)> {
	let scheme = address.get(..7)?;
	if !scheme.eq_ignore_ascii_case("http://") {
		return None;
	}
	let rest = address[7..].split('#').next()?;
	let end = rest.find(['/', '?']).unwrap_or(rest.len());
	let (authority, path) = rest.split_at(end);
	Some((
		authority,
		if path.starts_with('/') {
			path.to_owned()
		} else {
			format!("/{path}")
		},
	))
}

struct Head {
	method: String,
	target: String,
	minor_version: u8,
	headers: Vec<(String, Vec<u8>)>,
	/// What arrived behind the head.
	rest: Vec<u8>,
}

impl Head {
	fn read(client: &TcpStream) -> Result<Self, No> {
		let (mut bytes, mut buffer) = (Vec::new(), [0; 4096]);
		loop {
			let mut client = client;
			match client.read(&mut buffer)? {
				0 => return Err(No::Gone),
				count => bytes.extend_from_slice(&buffer[..count]),
			}
			let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
			let mut request = httparse::Request::new(&mut headers);
			match request.parse(&bytes) {
				Ok(httparse::Status::Complete(length)) => {
					return Ok(Self {
						method: request.method.unwrap_or_default().to_owned(),
						target: request.path.unwrap_or_default().to_owned(),
						minor_version: request.version.unwrap_or(1),
						headers: request
							.headers
							.iter()
							.map(|header| (header.name.to_ascii_lowercase(), header.value.to_vec()))
							.collect(),
						rest: bytes[length..].to_vec(),
					});
				}
				Ok(httparse::Status::Partial) if bytes.len() < LONGEST_HEAD => {}
				_ => return Err(No::Malformed),
			}
		}
	}

	fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> {
		self.headers
			.iter()
			.filter(move |(own, _)| own == name)
			.map(|(_, value)| value.as_slice())
	}

	fn has(&self, name: &str) -> bool {
		self.values(name).next().is_some()
	}

	/// How long the body is. What two servers could read in two ways is not let through.
	fn body(&self) -> Result<Body, No> {
		let lengths: Vec<_> = self.values("content-length").collect();
		let encodings: Vec<_> = self.values("transfer-encoding").collect();
		match (lengths.as_slice(), encodings.as_slice()) {
			([], []) => Ok(Body::Nothing),
			([], [encoding]) if encoding.eq_ignore_ascii_case(b"chunked") => Ok(Body::Chunks),
			([length], []) if !length.is_empty() && length.iter().all(u8::is_ascii_digit) => {
				let length = str::from_utf8(length)
					.ok()
					.and_then(|length| length.parse().ok());
				length.map(Body::Length).ok_or(No::Malformed)
			}
			_ => Err(No::Malformed),
		}
	}

	/// The same request as the server has to see it: for the host that was checked, whatever it said.
	fn for_server(&self, authority: &str, path: &str, upgrades: bool) -> Vec<u8> {
		let mut out = format!(
			"{} {path} HTTP/1.{}\r\nhost: {authority}\r\n",
			self.method, self.minor_version
		)
		.into_bytes();
		for (name, value) in &self.headers {
			let between_hops = name == "connection" || name == "upgrade" || name == "keep-alive";
			if name == "host" || name.starts_with("proxy-") || (between_hops && !upgrades) {
				continue;
			}
			out.extend_from_slice(name.as_bytes());
			out.extend_from_slice(b": ");
			out.extend_from_slice(value);
			out.extend_from_slice(b"\r\n");
		}
		out.extend_from_slice(if upgrades {
			b"\r\n"
		} else {
			b"connection: close\r\n\r\n"
		});
		out
	}
}

/// Says why to the program that asked. The agent reads it, and can tell the person or go another way.
fn answer_no(client: &TcpStream, no: &No) {
	let (status, text) = match no {
		No::Gone => return,
		No::Malformed => (
			"400 Bad Request",
			"this is not a request for a proxy.".to_owned(),
		),
		No::Busy => (
			"503 Service Unavailable",
			"too many connections at once.".to_owned(),
		),
		No::Unreachable(place) => ("502 Bad Gateway", format!("{place} can't be reached.")),
		No::Refused(Refusal { host, port, why }) => {
			let text = match why {
				Why::NotAllowed => {
					"is not in the list of hosts of this task. The person can allow it."
				}
				Why::Address => "is an address, and only names can be allowed.",
				Why::Inside => {
					"leads to this computer or its network, and nothing there is of this task."
				}
				Why::Disguised => "is not the host that the connection is for.",
			};
			("403 Forbidden", format!("{host}:{port} {text}"))
		}
	};
	answer(client, status, &text);
}

fn answer(mut client: &TcpStream, status: &str, text: &str) {
	let body = format!("The wall of this task: {text}\n");
	let length = body.len();
	let _ = client.write_all(
		format!(
			"HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
		)
		.as_bytes(),
	);
	end(client, Shutdown::Write);
	// Closing with something unread would cut the answer before it is read.
	let _ = client.set_read_timeout(Some(Duration::from_secs(1)));
	let _ = io::copy(&mut client.take(LONGEST_HEAD as u64), &mut io::sink());
}

#[cfg(test)]
mod tests {
	use std::{sync::mpsc, time::Instant};

	use super::{
		super::{keys, tls},
		*,
	};

	/// A server «outside» that says what it receives and answers each connection with the same.
	fn server(answer: &'static [u8]) -> (SocketAddr, mpsc::Receiver<Vec<u8>>) {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let address = listener.local_addr().unwrap();
		let (sender, receiver) = mpsc::channel();
		thread::spawn(move || {
			for stream in listener.incoming() {
				let (mut stream, sender) = (stream.unwrap(), sender.clone());
				thread::spawn(move || {
					let mut buffer = [0; 4096];
					stream
						.set_read_timeout(Some(Duration::from_millis(300)))
						.unwrap();
					let mut all = Vec::new();
					while let Ok(count @ 1..) = stream.read(&mut buffer) {
						all.extend_from_slice(&buffer[..count]);
					}
					let _ = stream.write_all(answer);
					let _ = sender.send(all);
				});
			}
		});
		(address, receiver)
	}

	/// A proxy where every name leads to `to`, which counts as outside or not.
	fn proxy(
		rules: &[&str],
		to: SocketAddr,
		is_outside: fn(IpAddr) -> bool,
	) -> (Proxy, Receiver<Refusal>, SocketAddr) {
		let door = TcpListener::bind("127.0.0.1:0").unwrap();
		let address = door.local_addr().unwrap();
		let ways = Ways {
			resolve: Box::new(move |_, _| Ok(vec![to])),
			is_outside,
			own_server: Box::new(|_| None),
			trust: Trust::of_this_computer(),
		};
		let rules = rules.iter().map(|rule| rule.parse().unwrap()).collect();
		let keys = keys::tests::none();
		let (proxy, refusals) = Proxy::open(door, rules, ways, keys).unwrap();
		(proxy, refusals, address)
	}

	fn ask(proxy: SocketAddr, bytes: &[u8]) -> TcpStream {
		let mut stream = TcpStream::connect(proxy).unwrap();
		stream
			.set_read_timeout(Some(Duration::from_secs(5)))
			.unwrap();
		stream.write_all(bytes).unwrap();
		stream
	}

	fn answer(mut stream: TcpStream) -> String {
		let mut all = Vec::new();
		let _ = stream.read_to_end(&mut all);
		String::from_utf8_lossy(&all).into_owned()
	}

	fn connect_to(host: &str) -> Vec<u8> {
		format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n\r\n").into_bytes()
	}

	#[test]
	fn a_tunnel_goes_to_the_host_it_was_opened_for() {
		let (to, received) = server(b"bye");
		let (_proxy, refusals, address) = proxy(&["a.example.com"], to, |_| true);
		let hello = tls::tests::hello("a.example.com");
		let said = answer(ask(
			address,
			&[connect_to("a.example.com:443"), hello.clone()].concat(),
		));
		assert!(
			said.starts_with("HTTP/1.1 200") && said.ends_with("bye"),
			"{said}"
		);
		assert_eq!(received.recv().unwrap(), hello);

		for other in [
			tls::tests::hello("b.example.com"),
			b"SSH-2.0-OpenSSH\r\n".to_vec(),
		] {
			let said = answer(ask(
				address,
				&[connect_to("a.example.com:443"), other].concat(),
			));
			assert!(!said.contains("bye"), "{said}");
			assert_eq!(received.recv().unwrap(), b"", "something got out");
		}
		let refusal = Refusal {
			host: "a.example.com".into(),
			port: 443,
			why: Why::Disguised,
		};
		assert_eq!(refusals.try_recv().unwrap(), refusal);
		assert!(refusals.try_recv().is_err(), "each thing is said once");
	}

	#[test]
	fn what_is_not_allowed_is_told_and_not_reached() {
		let (to, received) = server(b"bye");
		let (proxy, refusals, address) =
			proxy(&["a.example.com", "db.example.com:5432"], to, |_| false);
		for (request, host, port, why) in [
			(
				connect_to("other.example.com:443"),
				"other.example.com",
				443,
				Why::NotAllowed,
			),
			(
				connect_to("a.example.com:22"),
				"a.example.com",
				22,
				Why::NotAllowed,
			),
			(
				b"GET http://other.example.com/x HTTP/1.1\r\n\r\n".to_vec(),
				"other.example.com",
				80,
				Why::NotAllowed,
			),
			(connect_to("8.8.8.8:443"), "8.8.8.8", 443, Why::Address),
			(
				b"GET http://0x08080808/ HTTP/1.1\r\n\r\n".to_vec(),
				"0x08080808",
				80,
				Why::Address,
			),
			(connect_to("127.0.0.1:5432"), "127.0.0.1", 5432, Why::Inside),
			(
				b"GET http://localhost:3000/ HTTP/1.1\r\n\r\n".to_vec(),
				"localhost",
				3000,
				Why::Inside,
			),
			// Allowed, but the name leads inside.
			(
				connect_to("a.example.com:443"),
				"a.example.com",
				443,
				Why::Inside,
			),
			(
				connect_to("db.example.com:5432"),
				"db.example.com",
				5432,
				Why::Inside,
			),
		] {
			let said = answer(ask(address, &request));
			assert!(said.starts_with("HTTP/1.1 403"), "{said}");
			assert_eq!(
				refusals.try_recv().unwrap(),
				Refusal {
					host: host.into(),
					port,
					why
				}
			);
		}
		assert!(received.try_recv().is_err(), "something got out");

		answer(ask(address, &connect_to("other.example.com:443")));
		assert!(refusals.try_recv().is_err(), "each thing is said once");
		proxy.set_rules(vec!["a.example.com".parse().unwrap()]);
		answer(ask(address, &connect_to("other.example.com:443")));
		assert!(
			refusals.try_recv().is_ok(),
			"and again when the hosts change"
		);
	}

	#[test]
	fn what_is_not_for_a_proxy_is_malformed() {
		let (to, _received) = server(b"bye");
		let (_proxy, _refusals, address) = proxy(&["a.example.com"], to, |_| true);
		for request in [
			"GET / HTTP/1.1\r\nHost: a.example.com\r\n\r\n",
			"GET https://a.example.com/ HTTP/1.1\r\n\r\n",
			"GET http://a@a.example.com/ HTTP/1.1\r\n\r\n",
			"CONNECT a.example.com HTTP/1.1\r\n\r\n",
			"POST http://a.example.com/ HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n",
			"POST http://a.example.com/ HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
			"POST http://a.example.com/ HTTP/1.1\r\nContent-Length: +1\r\n\r\n",
			"POST http://a.example.com/ HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
			"nonsense\r\n\r\n",
		] {
			let said = answer(ask(address, request.as_bytes()));
			assert!(said.starts_with("HTTP/1.1 400"), "{request}: {said}");
		}
	}

	#[test]
	fn a_plain_request_goes_alone_and_for_its_host() {
		let (to, received) = server(b"HTTP/1.1 200 OK\r\n\r\nhi");
		let (_proxy, _refusals, address) = proxy(&["a.example.com"], to, |_| true);
		let second = "GET http://evil.example.com/ HTTP/1.1\r\nHost: evil.example.com\r\n\r\n";
		for (request, arrives) in [
			(
				"POST http://A.example.com/x?y#z HTTP/1.1\r\nHost: evil.example.com\r\nProxy-Authorization: secret\r\n\
				 Connection: keep-alive\r\nContent-Length: 4\r\nX-Own: 1\r\n\r\nbody",
				"POST /x?y HTTP/1.1\r\nhost: A.example.com\r\ncontent-length: 4\r\nx-own: 1\r\nconnection: close\r\n\r\nbody",
			),
			(
				"POST http://a.example.com HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n4;x=y\r\nbody\r\n0\r\nTrailer: 1\r\n\r\n",
				"POST / HTTP/1.1\r\nhost: a.example.com\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n4\r\nbody\r\n0\r\n\r\n",
			),
		] {
			assert!(answer(ask(address, format!("{request}{second}").as_bytes())).ends_with("hi"));
			assert_eq!(
				String::from_utf8(received.recv().unwrap()).unwrap(),
				arrives
			);
		}
	}

	#[test]
	fn a_host_that_is_taken_away_closes() {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let to = listener.local_addr().unwrap();
		let (proxy, _refusals, address) =
			proxy(&["a.example.com:99", "b.example.com:99"], to, |_| true);
		let open = |host: &str| {
			let mut stream = ask(address, &connect_to(host));
			let (mut server, _) = listener.accept().unwrap();
			let mut buffer = [0; 1024];
			assert!(stream.read(&mut buffer).unwrap() > 0);
			stream.write_all(b"ping").unwrap();
			assert_eq!(server.read(&mut buffer).unwrap(), 4);
			(stream, server)
		};
		let (mut first, _first_server) = open("a.example.com:99");
		let (mut second, mut second_server) = open("b.example.com:99");

		proxy.set_rules(vec!["b.example.com:99".parse().unwrap()]);
		assert_eq!(first.read(&mut [0; 8]).unwrap(), 0);
		second_server.write_all(b"pong").unwrap();
		assert_eq!(second.read(&mut [0; 8]).unwrap(), 4);

		let start = Instant::now();
		drop(proxy);
		assert_eq!(second.read(&mut [0; 8]).unwrap(), 0);
		assert!(start.elapsed() < Duration::from_secs(2));
		// A program that another test is starting has the door too, until it runs.
		while TcpStream::connect(address).is_ok() {
			assert!(start.elapsed() < Duration::from_secs(5));
		}
	}
}
