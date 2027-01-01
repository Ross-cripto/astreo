//! Tries to take a key out of a wall, against a host of our own that says everything it is told.

use std::{
	io::{Read, Write},
	net::{SocketAddr, TcpListener},
	sync::{Mutex, mpsc},
	thread,
	time::Duration,
};

use http_body_util::{BodyExt, Full, StreamBody, combinators::BoxBody};
use hyper::{
	HeaderMap, Request, Response, StatusCode, Version,
	body::{Bytes, Frame, Incoming},
	service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::{
	TlsAcceptor,
	rustls::{ClientConfig, ClientConnection, StreamOwned},
};

use super::*;
use crate::sandbox::proxy::{Proxy, Ways};

/// The keys of a wall that has none.
pub(in crate::sandbox) fn none() -> Keys {
	let folder = tempfile::tempdir().unwrap();
	Keys::new(folder.path().to_owned(), &Trust::new(Vec::new()), None).unwrap()
}

const HOST: &str = "api.example.com";
const VALUE: &str = "sk_live_\"a/b+c=\"_0123456789";
const SEED: [u8; 32] = [7; 32];

#[derive(Debug, Default)]
struct Ring {
	keys: Mutex<Vec<WallKey>>,
	used: Mutex<Vec<KeyId>>,
	is_shut: bool,
}

impl Keyring for Ring {
	fn keys(&self) -> Vec<WallKey> {
		self.keys.lock().unwrap().clone()
	}

	fn value(&self, _: KeyId) -> Option<Secret> {
		(!self.is_shut).then(|| Secret::new(VALUE.to_owned()))
	}

	fn used(&self, key: KeyId) {
		self.used.lock().unwrap().push(key);
	}

	fn ask(&self, name: &str, host: &str) -> Result<&'static str, &'static str> {
		if (name, host) == ("API_KEY", HOST) {
			self.keys.lock().unwrap().push(key(HOST));
			Ok("noted")
		} else {
			Err("no")
		}
	}
}

fn key(host: &str) -> WallKey {
	WallKey {
		id: KeyId(1),
		name: "API_KEY".into(),
		hosts: vec![host.into()],
		stand_in: StandIn::of(&SEED, 1),
		version: 0,
	}
}

fn stand_in() -> String {
	StandIn::of(&SEED, 1).0
}

/// What a host was told.
#[derive(Debug)]
struct Heard {
	version: Version,
	address: String,
	headers: HeaderMap,
	body: Bytes,
}

impl Heard {
	fn header(&self, name: &str) -> String {
		let values: Vec<_> = (self.headers.get_all(name).iter())
			.map(|value| String::from_utf8_lossy(value.as_bytes()))
			.collect();
		values.join("|")
	}
}

type Answer = Response<BoxBody<Bytes, std::io::Error>>;

fn whole(body: impl Into<Bytes>) -> BoxBody<Bytes, std::io::Error> {
	Full::new(body.into())
		.map_err(|never| match never {})
		.boxed()
}

fn in_pieces(pieces: Vec<Frame<Bytes>>) -> BoxBody<Bytes, std::io::Error> {
	let (sender, receiver) = tokio::sync::mpsc::channel(1);
	tokio::spawn(async move {
		for piece in pieces {
			_ = sender.send(Ok(piece)).await;
		}
	});
	StreamBody::new(Received(receiver)).boxed()
}

struct Received(tokio::sync::mpsc::Receiver<std::io::Result<Frame<Bytes>>>);

impl futures_core::Stream for Received {
	type Item = std::io::Result<Frame<Bytes>>;

	fn poll_next(
		mut self: std::pin::Pin<&mut Self>,
		context: &mut std::task::Context,
	) -> std::task::Poll<Option<Self::Item>> {
		self.0.poll_recv(context)
	}
}

/// A host of the internet, which is here, and a wall whose every name leads to it.
pub(in crate::sandbox) struct Scene {
	heard: mpsc::Receiver<Heard>,
	address: SocketAddr,
	trust: Trust,
}

impl Scene {
	/// A host that speaks these protocols and answers with `answer`.
	fn new(
		name: &'static str,
		protocol: &'static [u8],
		answer: impl Fn(&Request<()>, &Bytes) -> Answer + Send + Sync + 'static,
	) -> Self {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let address = listener.local_addr().unwrap();
		listener.set_nonblocking(true).unwrap();
		let world = Authority::new().unwrap();
		let trust = Trust::new(vec![world.certificate().clone()]);
		let acceptor = TlsAcceptor::from(world.answers_as(name, Some(protocol)).unwrap());
		let (sender, heard) = mpsc::channel();
		let answer = Arc::new(answer);
		thread::spawn(move || {
			let runtime = tokio::runtime::Builder::new_current_thread()
				.enable_all()
				.build()
				.unwrap();
			runtime.block_on(async move {
				let listener = tokio::net::TcpListener::from_std(listener).unwrap();
				loop {
					let (stream, _) = listener.accept().await.unwrap();
					let (acceptor, sender, answer) =
						(acceptor.clone(), sender.clone(), answer.clone());
					tokio::spawn(async move {
						let Ok(stream) = acceptor.accept(stream).await else {
							return;
						};
						let service = service_fn(move |mut request: Request<Incoming>| {
							let (sender, answer) = (sender.clone(), answer.clone());
							async move {
								let upgrade = hyper::upgrade::on(&mut request);
								let (parts, body) = request.into_parts();
								let body = body.collect().await.unwrap().to_bytes();
								_ = sender.send(Heard {
									version: parts.version,
									address: parts.uri.to_string(),
									headers: parts.headers.clone(),
									body: body.clone(),
								});
								let answer = answer(&Request::from_parts(parts, ()), &body);
								if answer.status() == StatusCode::SWITCHING_PROTOCOLS {
									tokio::spawn(talk(upgrade));
								}
								Ok::<_, std::convert::Infallible>(answer)
							}
						});
						let io = TokioIo::new(stream);
						if protocol == b"h2" {
							_ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
								.serve_connection(io, service)
								.await;
						} else {
							_ = hyper::server::conn::http1::Builder::new()
								.serve_connection(io, service)
								.with_upgrades()
								.await;
						}
					});
				}
			});
		});
		Self {
			heard,
			address,
			trust,
		}
	}

	/// The one that says back all that it heard.
	pub(in crate::sandbox) fn echo() -> Self {
		Self::new(HOST, b"http/1.1", echo)
	}

	/// It has the key of the host as soon as the task asks for it.
	pub(in crate::sandbox) fn keyring(&self) -> Arc<dyn Keyring> {
		Arc::new(Ring::default())
	}

	pub(in crate::sandbox) fn was_given_the_value(&self) -> bool {
		use base64::{Engine as _, prelude::BASE64_STANDARD};
		let pair = BASE64_STANDARD.encode(format!("{VALUE}:"));
		self.heard.try_iter().any(|heard| {
			heard.header("x-api-key") == VALUE
				|| heard.header("authorization").ends_with(&pair)
				|| heard
					.address
					.ends_with("sk_live_%22a%2Fb%2Bc%3D%22_0123456789")
		})
	}

	pub(in crate::sandbox) fn ways(&self) -> Ways {
		let address = self.address;
		Ways {
			resolve: Box::new(move |_, _| Ok(vec![address])),
			is_outside: |_| true,
			own_server: Box::new(|_| None),
			trust: self.trust.clone(),
		}
	}

	fn wall(&self, keys: Vec<WallKey>, hosts: &[&str]) -> Opened {
		self.wall_with(keys, hosts, Ring::default())
	}

	fn wall_with(&self, keys: Vec<WallKey>, hosts: &[&str], ring: Ring) -> Opened {
		let folder = tempfile::tempdir().unwrap();
		*ring.keys.lock().unwrap() = keys;
		let ring = Arc::new(ring);
		let held = Keys::new(folder.path().to_owned(), &self.trust, Some(ring.clone())).unwrap();
		let own = held.authority.certificate().clone();
		let door = TcpListener::bind("127.0.0.1:0").unwrap();
		let address = door.local_addr().unwrap();
		let hosts = hosts.iter().map(|host| host.parse().unwrap()).collect();
		let (proxy, _) = Proxy::open(door, hosts, self.ways(), held).unwrap();
		Opened {
			proxy,
			address,
			inside: Trust::new(vec![own]),
			world: self.trust.clone(),
			ring,
			_folder: folder,
		}
	}
}

/// What a host says when it speaks by a WebSocket: a value in two pieces with a ping in between.
async fn talk(upgrade: hyper::upgrade::OnUpgrade) {
	let mut stream = TokioIo::new(upgrade.await.unwrap());
	let mut asked = [0; 6];
	stream.read_exact(&mut asked).await.unwrap();
	let (one, other) = VALUE.split_at(9);
	let mut say = vec![0x01, one.len() as u8];
	say.extend(one.as_bytes());
	say.extend(b"\x89\x02hi");
	say.extend([0x80, other.len() as u8]);
	say.extend(other.as_bytes());
	say.extend(b"\x88\x00");
	stream.write_all(&say).await.unwrap();
}

struct Opened {
	proxy: Proxy,
	address: SocketAddr,
	/// Who the programs of the task trust besides the world.
	inside: Trust,
	world: Trust,
	ring: Arc<Ring>,
	_folder: tempfile::TempDir,
}

type Tls = StreamOwned<ClientConnection, TcpStream>;

impl Opened {
	fn set_keys(&self, keys: Vec<WallKey>) {
		*self.ring.keys.lock().unwrap() = keys;
		self.proxy.renew_keys().unwrap();
	}

	fn tunnel(&self, host: &str) -> TcpStream {
		let (stream, head) = self.ask_for(&format!("{host}:443"));
		assert!(head.starts_with(b"HTTP/1.1 200"), "{head:?}");
		stream
	}

	/// What the wall says of a tunnel to there.
	fn ask_for(&self, place: &str) -> (TcpStream, Vec<u8>) {
		let mut stream = TcpStream::connect(self.address).unwrap();
		stream
			.set_read_timeout(Some(Duration::from_secs(10)))
			.unwrap();
		write!(stream, "CONNECT {place} HTTP/1.1\r\n\r\n").unwrap();
		let mut head = Vec::new();
		while !head.ends_with(b"\r\n\r\n") {
			let mut byte = [0];
			if stream.read(&mut byte).unwrap() == 0 {
				break;
			}
			head.push(byte[0]);
		}
		(stream, head)
	}

	/// Starts the TLS with who is trusted in there, or with the world only.
	fn connect(&self, host: &str, trusts_wall: bool) -> std::io::Result<Tls> {
		let trust = if trusts_wall {
			&self.inside
		} else {
			&self.world
		};
		let config = client_config(trust, b"http/1.1");
		let name = host.to_owned().try_into().unwrap();
		let connection = ClientConnection::new(config, name).unwrap();
		let mut stream = StreamOwned::new(connection, self.tunnel(host));
		stream.flush()?;
		Ok(stream)
	}

	/// Says this to the host as it is, and gives what comes until the end.
	fn say(&self, text: &str) -> String {
		let mut stream = self.connect(HOST, true).unwrap();
		stream.write_all(text.as_bytes()).unwrap();
		read_all(stream)
	}

	fn get(&self, address: &str, headers: &str) -> String {
		self.say(&format!(
			"GET {address} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n{headers}\r\n"
		))
	}

	fn post(&self, address: &str, kind: &str, body: &str) -> String {
		self.say(&format!(
			"POST {address} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\nContent-Type: {kind}\r\n\
			 Content-Length: {}\r\n\r\n{body}",
			body.len()
		))
	}
}

fn client_config(trust: &Trust, protocol: &[u8]) -> Arc<ClientConfig> {
	let mut config = ClientConfig::builder_with_provider(provider())
		.with_safe_default_protocol_versions()
		.unwrap()
		.with_root_certificates(trust.roots.clone())
		.with_no_client_auth();
	config.alpn_protocols = vec![protocol.to_vec()];
	Arc::new(config)
}

fn read_all(mut stream: impl Read) -> String {
	let (mut all, mut buffer) = (Vec::new(), [0; 4096]);
	// Without a goodbye it has ended too.
	while let Ok(count @ 1..) = stream.read(&mut buffer) {
		all.extend_from_slice(&buffer[..count]);
	}
	String::from_utf8_lossy(&all).into_owned()
}

/// A host that says back all that it heard, in the headers and in the body.
fn echo(request: &Request<()>, body: &Bytes) -> Answer {
	let mut said = format!("{} ", request.uri()).into_bytes();
	let mut answer = Response::builder();
	for (name, value) in request.headers() {
		said.extend_from_slice(value.as_bytes());
		said.push(b' ');
		answer = answer.header(format!("x-said-{name}"), value);
	}
	said.extend_from_slice(body);
	answer.body(whole(said)).unwrap()
}

fn stars() -> String {
	"*".repeat(VALUE.len())
}

#[test]
fn the_host_gets_the_value_and_the_task_never_does() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	let said = wall.get("/me", &format!("Authorization: Bearer {}\r\n", stand_in()));
	let heard = scene.heard.recv().unwrap();
	assert_eq!(heard.header("authorization"), format!("Bearer {VALUE}"));
	assert_eq!(heard.address, "/me");
	assert_eq!(heard.header("host"), HOST);
	assert!(said.starts_with("HTTP/1.1 200"), "{said}");
	assert!(
		said.contains(&format!("x-said-authorization: Bearer {}", stars())),
		"{said}"
	);
	assert!(!said.contains("sk_live"), "{said}");
	assert_eq!(*wall.ring.used.lock().unwrap(), [KeyId(1)]);

	// As `curl -u` does it, and as an address and a form do.
	use base64::{Engine as _, prelude::BASE64_STANDARD};
	let pair = BASE64_STANDARD.encode(format!("{}:", stand_in()));
	let said = wall.get("/me", &format!("Authorization: Basic {pair}\r\n"));
	let pair = BASE64_STANDARD.encode(format!("{VALUE}:"));
	assert_eq!(
		scene.heard.recv().unwrap().header("authorization"),
		format!("Basic {pair}")
	);
	assert!(!said.contains(&pair[..12]), "{said}");

	let said = wall.get(&format!("/me?key={}&a=1", stand_in()), "");
	let escaped = "sk_live_%22a%2Fb%2Bc%3D%22_0123456789";
	assert_eq!(
		scene.heard.recv().unwrap().address,
		format!("/me?key={escaped}&a=1")
	);
	assert!(!said.contains("sk_live"), "{said}");

	let json = format!(r#"{{"api_key": "{}", "text": "hi"}}"#, stand_in());
	let said = wall.post("/me", "application/json; charset=utf-8", &json);
	let body = scene.heard.recv().unwrap().body;
	let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
	assert_eq!(body["api_key"], VALUE);
	assert!(!said.contains("sk_live"), "{said}");
}

#[test]
fn a_key_goes_only_where_a_credential_does() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	let stand_in = stand_in();
	// A letter, a page, the name of a file, the secret of a webhook: all of them would bring it back.
	wall.post(
		"/emails",
		"application/json",
		&format!(r#"{{"text":"{stand_in}"}}"#),
	);
	assert!(
		scene
			.heard
			.recv()
			.unwrap()
			.body
			.ends_with(format!("{stand_in}\"}}").as_bytes())
	);
	wall.get(&format!("/files/{stand_in}"), "");
	assert_eq!(
		scene.heard.recv().unwrap().address,
		format!("/files/{stand_in}")
	);
	wall.say(&format!(
		"POST /hooks HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\nPrivate-Token: mine\r\n\
		 Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\ntoken={stand_in}",
		stand_in.len() + 6
	));
	assert_eq!(
		scene.heard.recv().unwrap().body,
		format!("token={stand_in}")
	);
	assert!(wall.ring.used.lock().unwrap().is_empty());
}

#[test]
fn another_host_gets_only_the_stand_in_and_is_not_opened() {
	let scene = Scene::new("other.example.com", b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &["other.example.com"]);
	// It is the certificate of the host itself: nobody is in the middle.
	let mut stream = wall.connect("other.example.com", false).unwrap();
	let authorization = format!("Bearer {}", stand_in());
	write!(
		stream,
		"GET / HTTP/1.1\r\nHost: other.example.com\r\nConnection: close\r\nAuthorization: {authorization}\r\n\r\n"
	)
	.unwrap();
	assert!(read_all(stream).starts_with("HTTP/1.1 200"));
	assert_eq!(
		scene.heard.recv().unwrap().header("authorization"),
		authorization
	);

	// And in the one that has a key, who trusts only the world is told that somebody is.
	assert!(wall.connect(HOST, false).is_err());
}

#[test]
fn a_key_opens_one_host_and_one_port() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	for place in [
		format!("{HOST}:8443"),
		format!("{HOST}:80"),
		format!("a.{HOST}:443"),
		format!("{HOST}.evil.com:443"),
		format!("{}.{HOST}:443", stand_in()),
	] {
		let (_, said) = wall.ask_for(&place);
		assert!(said.starts_with(b"HTTP/1.1 403"), "{place}");
	}
	assert!(scene.heard.try_recv().is_err());
}

#[test]
fn a_value_inside_another_does_not_leave_the_rest_in_sight() {
	let (short, long) = ("sk_0123456789", "sk_0123456789_and_more");
	for values in [[short, long], [long, short]] {
		let values = values.map(|value| Secret::new(value.to_owned()));
		let forms = clean::Forms::of(&values);
		let mut said = format!("a {long} b {short} c").into_bytes();
		assert!(forms.cover(&mut said));
		let covered = [long, short].map(|value| "*".repeat(value.len()));
		assert_eq!(
			said,
			format!("a {} b {} c", covered[0], covered[1]).as_bytes()
		);
	}
}

#[test]
fn who_is_not_the_host_gets_nothing() {
	// The name leads to another computer, whose certificate is good, but for its own name.
	let scene = Scene::new("evil.example.com", b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	let said = wall.get("/", &format!("Authorization: {}\r\n", stand_in()));
	assert!(
		said.starts_with("HTTP/1.1 502") && said.contains("certificate"),
		"{said}"
	);
	assert!(scene.heard.try_recv().is_err());
	assert!(wall.ring.used.lock().unwrap().is_empty());
}

#[test]
fn a_request_is_one_and_for_its_host() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	let authorization = format!("Authorization: {}\r\n", stand_in());
	for (head, status) in [
		("GET / HTTP/1.1\r\nHost: evil.example.com\r\n", "421"),
		(
			"GET / HTTP/1.1\r\nHost: api.example.com\r\nHost: evil.example.com\r\n",
			"421",
		),
		("GET / HTTP/1.1\r\nHost: api.example.com:8443\r\n", "421"),
		("GET / HTTP/1.1\r\n", "421"),
		(
			"GET https://evil.example.com/ HTTP/1.1\r\nHost: api.example.com\r\n",
			"421",
		),
		(
			"GET http://a@api.example.com/ HTTP/1.1\r\nHost: api.example.com\r\n",
			"421",
		),
		(
			"POST / HTTP/1.1\r\nHost: api.example.com\r\nContent-Length: 4\r\nContent-Length: 5\r\n",
			"400",
		),
		(
			"POST / HTTP/1.1\r\nHost: api.example.com\r\nTransfer-Encoding: chunked, gzip\r\n",
			"400",
		),
		(
			"CONNECT api.example.com:443 HTTP/1.1\r\nHost: api.example.com\r\n",
			"400",
		),
	] {
		let said = wall.say(&format!(
			"{head}{authorization}Connection: close\r\n\r\n0\r\n\r\n"
		));
		assert!(
			said.starts_with(&format!("HTTP/1.1 {status}")),
			"{head}: {said}"
		);
		assert!(scene.heard.try_recv().is_err(), "{head}");
	}
	// What one of the two could take as another request is a body for both.
	let inner = "GET /evil HTTP/1.1\r\nHost: evil.example.com\r\n\r\n";
	wall.say(&format!(
		"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\nContent-Length: 4\r\nHost: {HOST}\r\n\
		 Connection: close, content-length\r\n\r\n{:x}\r\n{inner}\r\n0\r\n\r\n",
		inner.len()
	));
	let heard = scene.heard.try_recv().unwrap();
	assert_eq!(heard.body, inner);
	assert!(heard.header("content-length").is_empty());
	assert!(scene.heard.try_recv().is_err());
}

#[test]
fn what_comes_back_is_cleaned_however_it_comes() {
	let scene = Scene::new(HOST, b"http/1.1", |request, _| {
		let data = |text: &str| Frame::data(Bytes::copy_from_slice(text.as_bytes()));
		let (one, other) = VALUE.split_at(11);
		let answer = Response::builder();
		match request.uri().path() {
			"/pieces" => answer.body(in_pieces(vec![
				data("so "),
				data(one),
				data(other),
				data("!"),
			])),
			"/away" => (answer.status(302))
				.header("location", format!("https://evil.example.com/?k={VALUE}"))
				.body(whole("")),
			"/packed" => answer
				.header("content-encoding", "gzip")
				.body(whole("\u{1f}")),
			_ => answer.body(whole(format!("{:?}", request.headers()))),
		}
		.unwrap()
	});
	let wall = scene.wall(vec![key(HOST)], &[]);
	let said = wall.get("/pieces", "");
	assert!(
		said.contains("transfer-encoding: chunked") && !said.contains("sk_live"),
		"{said}"
	);
	let letters: String = said.split("\r\n\r\n").skip(1).collect();
	assert_eq!(letters.matches('*').count(), VALUE.len(), "{said}");
	let said = wall.get("/away", "");
	assert!(said.contains(&format!("?k={}", stars())), "{said}");
	assert!(wall.get("/packed", "").starts_with("HTTP/1.1 502"));
	for _ in 0..3 {
		scene.heard.recv().unwrap();
	}
	// The task can't ask for it compressed, nor in pieces of its own.
	wall.get(
		"/",
		"Accept-Encoding: gzip, br\r\nRange: bytes=0-9\r\nProxy-Authorization: a\r\n",
	);
	let heard = scene.heard.recv().unwrap();
	assert_eq!(heard.header("accept-encoding"), "identity");
	assert!(
		heard.headers.get("range").is_none() && heard.headers.get("proxy-authorization").is_none()
	);
}

#[test]
fn what_is_written_line_by_line_comes_at_once() {
	let scene = Scene::new(HOST, b"http/1.1", |_, _| {
		let (sender, receiver) = tokio::sync::mpsc::channel(1);
		tokio::spawn(async move {
			_ = sender
				.send(Ok(Frame::data(Bytes::from("data: 1\n\n"))))
				.await;
			// The task leaves before this one.
			tokio::time::sleep(Duration::from_secs(60)).await;
			drop(sender);
		});
		Response::new(StreamBody::new(Received(receiver)).boxed())
	});
	let wall = scene.wall(vec![key(HOST)], &[]);
	let mut stream = wall.connect(HOST, true).unwrap();
	write!(stream, "GET / HTTP/1.1\r\nHost: {HOST}\r\n\r\n").unwrap();
	let mut said = Vec::new();
	while !said.windows(7).any(|it| it == b"data: 1") {
		let mut buffer = [0; 512];
		let count = stream.read(&mut buffer).unwrap();
		assert!(count > 0);
		said.extend_from_slice(&buffer[..count]);
	}
}

#[test]
fn a_long_body_goes_as_it_comes() {
	let scene = Scene::new(HOST, b"http/1.1", |_, body| {
		Response::new(whole(body.len().to_string()))
	});
	let wall = scene.wall(vec![key(HOST)], &[]);
	let mut stream = wall.connect(HOST, true).unwrap();
	let (piece, pieces) = (vec![b'x'; 1 << 20], 24);
	write!(
		stream,
		"POST / HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\nExpect: 100-continue\r\n\
		 Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
		piece.len() * pieces
	)
	.unwrap();
	// It is not told to go on by who would have to wait for the host to say it.
	let mut first = [0; 25];
	stream.read_exact(&mut first).unwrap();
	assert_eq!(&first, b"HTTP/1.1 100 Continue\r\n\r\n");
	for _ in 0..pieces {
		stream.write_all(&piece).unwrap();
	}
	assert!(read_all(stream).ends_with(&(piece.len() * pieces).to_string()));
	assert!(scene.heard.recv().unwrap().headers.get("expect").is_none());
}

#[test]
fn a_websocket_is_cleaned_message_by_message() {
	let scene = Scene::new(HOST, b"http/1.1", |_, _| {
		(Response::builder().status(101))
			.header("connection", "upgrade")
			.header("upgrade", "websocket")
			.body(whole(""))
			.unwrap()
	});
	let wall = scene.wall(vec![key(HOST)], &[]);
	let mut stream = wall.connect(HOST, true).unwrap();
	write!(
		stream,
		"GET /ws HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: {0}\r\n\
		 Sec-WebSocket-Extensions: permessage-deflate\r\nAuthorization: {0}\r\n\r\n",
		stand_in()
	)
	.unwrap();
	let heard = scene.heard.recv().unwrap();
	assert_eq!(heard.header("authorization"), VALUE);
	assert_eq!(heard.header("sec-websocket-key"), stand_in());
	assert!(heard.headers.get("sec-websocket-extensions").is_none());
	stream.write_all(b"\x81\x80\0\0\0\0").unwrap();
	let said = read_all(stream);
	let (head, frames) = said.split_once("\r\n\r\n").unwrap();
	assert!(head.starts_with("HTTP/1.1 101"), "{head}");
	// The ping goes first, and then the message in one piece.
	assert!(
		frames.contains("hi") && frames.contains(&stars()),
		"{frames:?}"
	);
	assert!(!frames.contains("sk_live"), "{frames:?}");
}

#[test]
fn without_the_storage_nothing_goes_out() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let ring = Ring {
		is_shut: true,
		..Ring::default()
	};
	let wall = scene.wall_with(vec![key(HOST)], &[], ring);
	let said = wall.get("/", "");
	assert!(said.starts_with("HTTP/1.1 503"), "{said}");
	assert!(scene.heard.try_recv().is_err());
}

#[test]
fn a_key_that_changes_closes_what_was_open_with_it() {
	let scene = Scene::new(HOST, b"http/1.1", echo);
	let wall = scene.wall(vec![key(HOST)], &[]);
	let mut stream = wall.connect(HOST, true).unwrap();
	write!(stream, "GET / HTTP/1.1\r\nHost: {HOST}\r\n\r\n").unwrap();
	assert!(stream.read(&mut [0; 4096]).unwrap() > 0);
	let other = WallKey {
		version: 1,
		..key(HOST)
	};
	wall.set_keys(vec![other]);
	while let Ok(1..) = stream.read(&mut [0; 4096]) {}
	write!(stream, "GET / HTTP/1.1\r\nHost: {HOST}\r\n\r\n").unwrap_or_default();
	assert!(!matches!(stream.read(&mut [0; 9]), Ok(1..)));

	wall.set_keys(Vec::new());
	let mut stream = TcpStream::connect(wall.address).unwrap();
	write!(stream, "CONNECT {HOST}:443 HTTP/1.1\r\n\r\n").unwrap();
	assert!(read_all(stream).starts_with("HTTP/1.1 403"));
}

#[test]
fn http_2_is_the_same_with_many_requests_at_once() {
	let scene = Scene::new(HOST, b"h2", |request, body| {
		let (one, other) = VALUE.split_at(5);
		let data = |bytes: Vec<u8>| Frame::data(Bytes::from(bytes));
		if request.uri().path() == "/grpc" {
			// Two messages, the second one in two pieces, and how it went at the end.
			let mut first = vec![0, 0, 0, 0, VALUE.len() as u8];
			first.extend(VALUE.as_bytes());
			let mut second = vec![0, 0, 0, 0, VALUE.len() as u8];
			second.extend(one.as_bytes());
			let mut trailers = HeaderMap::new();
			trailers.insert("grpc-message", VALUE.parse().unwrap());
			return Response::builder()
				.header("content-type", "application/grpc")
				.body(in_pieces(vec![
					data(first),
					data(second),
					data(other.into()),
					Frame::trailers(trailers),
				]))
				.unwrap();
		}
		echo(request, body)
	});
	let wall = scene.wall(vec![key(HOST)], &[]);
	let tunnel = wall.tunnel(HOST);
	tunnel.set_nonblocking(true).unwrap();
	let runtime = tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap();
	runtime.block_on(async {
		let stream = tokio::net::TcpStream::from_std(tunnel).unwrap();
		let config = client_config(&wall.inside, b"h2");
		let stream = tokio_rustls::TlsConnector::from(config)
			.connect(HOST.try_into().unwrap(), stream)
			.await
			.unwrap();
		let (sender, connection) =
			hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
				.await
				.unwrap();
		tokio::spawn(connection);
		let ask = |address: String| {
			let mut sender = sender.clone();
			async move {
				let request = Request::get(address)
					.header("x-api-key", stand_in())
					.header("te", "trailers")
					.body(Full::new(Bytes::new()))
					.unwrap();
				let answer = sender.send_request(request).await.unwrap();
				let (parts, body) = answer.into_parts();
				let all = body.collect().await.unwrap();
				let trailers = all.trailers().cloned();
				(parts, all.to_bytes(), trailers)
			}
		};
		let many = (0..20).map(|index| tokio::spawn(ask(format!("https://{HOST}/{index}"))));
		for one in many.collect::<Vec<_>>() {
			let (parts, body, _) = one.await.unwrap();
			assert_eq!(parts.status, 200);
			assert_eq!(parts.headers["x-said-x-api-key"], stars());
			assert!(!String::from_utf8_lossy(&body).contains("sk_live"));
		}
		let heard: Vec<_> = scene.heard.try_iter().collect();
		assert_eq!(heard.len(), 20);
		assert!(
			heard
				.iter()
				.all(|it| it.header("x-api-key") == VALUE && it.version == Version::HTTP_2)
		);

		let (_, body, trailers) = ask(format!("https://{HOST}/grpc")).await;
		let message = format!("\0\0\0\0{}{}", char::from(VALUE.len() as u8), stars());
		assert_eq!(body, message.repeat(2));
		assert_eq!(trailers.unwrap()["grpc-message"], stars());

		let (parts, ..) = ask("https://evil.example.com/".to_owned()).await;
		assert_eq!(parts.status, 421);
	});
}

#[test]
fn nothing_that_prints_a_key_says_it() {
	let secret = Secret::new(VALUE.to_owned());
	assert!(!format!("{secret:?} {:?}", Some(&secret)).contains("sk_"));
	let same = Secret::new(VALUE.to_owned());
	assert!(secret == secret.clone() && secret != same);
	assert_ne!(StandIn::of(&SEED, 1), StandIn::of(&SEED, 2));
}
