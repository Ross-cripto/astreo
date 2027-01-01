//! A connection of a task with a host that has keys, opened: we are the host for the task, and the
//! task for the host.

use std::{
	io,
	net::TcpStream,
	pin::Pin,
	sync::{Arc, Mutex, PoisonError},
	task::{Context, Poll},
	time::Duration,
};

use http_body_util::{BodyExt, Either, Full};
use hyper::{
	HeaderMap, Method, Request, Response, StatusCode, Uri, Version,
	body::{Body, Bytes, Frame, Incoming, SizeHint},
	client,
	ext::ReasonPhrase,
	header,
	header::{HeaderName, HeaderValue},
	server,
	service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use tokio::{
	io::{AsyncRead, AsyncWrite, ReadBuf},
	sync::Notify,
	task::JoinHandle,
	time::timeout,
};
use tokio_rustls::{
	LazyConfigAcceptor, TlsConnector,
	client::TlsStream,
	rustls::{ClientConfig, pki_types::ServerName, server::Acceptor},
};

use super::{
	Keyring, Keys, WallKey,
	clean::{Cleaner, Forms},
	place::{BodyKind, Live, Placing, say_who_asks},
	provider, websocket,
};

const HTTP_2: &[u8] = b"h2";
const HTTP_1: &[u8] = b"http/1.1";

const GREETING: Duration = Duration::from_secs(20);
/// What was going when the host left can still end.
const GOODBYE: Duration = Duration::from_secs(30);
/// A body where a credential is looked for has to be read whole, and none that has one is long.
const LONGEST_BODY: usize = 1024 * 1024;
const LONGEST_HEADERS: u32 = 64 * 1024;

/// What the task gets in the place of an answer.
enum No {
	/// The storage of the system didn't give the value of a key.
	Missing,
	NotThatHost,
	Ambiguous,
	DoesNotFit,
	Compressed,
	Unreachable,
}

/// All that the requests of a connection share.
struct Session {
	host: String,
	keys: Vec<Live>,
	forms: Arc<Forms>,
	ring: Option<Arc<dyn Keyring>>,
	/// What the connection became, when it is not HTTP any more.
	websocket: Mutex<Option<JoinHandle<()>>>,
}

pub(super) fn attend(
	keys: &Keys,
	host: &str,
	wanted: Vec<WallKey>,
	first: Vec<u8>,
	client: &TcpStream,
	server: &TcpStream,
) -> io::Result<()> {
	let ring = keys.ring.clone();
	// Before anything else, because it can wait for the person to open the storage.
	let found: Option<Vec<_>> = (wanted.into_iter())
		.map(|key| {
			let value = ring.as_ref()?.value(key.id)?;
			Some(Live {
				id: key.id,
				stand_in: key.stand_in,
				value,
			})
		})
		.collect();
	// Without one of the values, its host could say it and nobody would notice.
	let refusal = found.is_none().then_some(No::Missing);
	let live = found.unwrap_or_default();
	let session = Arc::new(Session {
		host: host.to_owned(),
		forms: Arc::new(Forms::of(live.iter().map(|key| &key.value))),
		keys: live,
		ring,
		websocket: Mutex::default(),
	});
	let (client, server) = (client.try_clone()?, server.try_clone()?);
	client.set_nonblocking(true)?;
	server.set_nonblocking(true)?;
	tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()?
		.block_on(async {
			let client = Prefixed {
				first,
				read: 0,
				stream: tokio::net::TcpStream::from_std(client)?,
			};
			let server = tokio::net::TcpStream::from_std(server)?;
			run(keys, session, refusal, client, server).await
		})
}

async fn run(
	keys: &Keys,
	session: Arc<Session>,
	mut refusal: Option<No>,
	client: Prefixed,
	server: tokio::net::TcpStream,
) -> io::Result<()> {
	let hello = timeout(
		GREETING,
		LazyConfigAcceptor::new(Acceptor::default(), client),
	)
	.await??;
	// It was already looked at, by who doesn't read it in the same way.
	if hello.client_hello().server_name() != Some(&*session.host) {
		return Err(io::ErrorKind::InvalidData.into());
	}
	let offered: Vec<Vec<u8>> = (hello.client_hello().alpn().into_iter().flatten())
		.filter(|protocol| [HTTP_2, HTTP_1].contains(protocol))
		.map(<[u8]>::to_vec)
		.collect();

	let mut upstream = None;
	if refusal.is_none() {
		match greet(keys, &session.host, offered.clone(), server).await {
			Ok(stream) => upstream = Some(stream),
			Err(_) => refusal = Some(No::Unreachable),
		}
	}
	let chosen = match &upstream {
		Some(stream) => stream.get_ref().1.alpn_protocol().map(<[u8]>::to_vec),
		None => offered.first().cloned(),
	};
	// A host that doesn't choose speaks the oldest.
	let chosen = chosen.or_else(|| offered.iter().find(|it| *it == HTTP_1).cloned());
	let config = keys
		.authority
		.answers_as(&session.host, chosen.as_deref())?;
	let client = timeout(GREETING, hello.into_stream(config)).await??;
	let is_2 = chosen.as_deref() == Some(HTTP_2);

	let gone = Arc::new(Notify::new());
	let sender = match upstream {
		Some(stream) => Some(
			Sender::new(stream, is_2, gone.clone())
				.await
				.map_err(io::Error::other)?,
		),
		None => None,
	};
	let refusal = Arc::new(refusal);
	let shared = session.clone();
	let service = service_fn(move |request| {
		let (session, sender, refusal) = (shared.clone(), sender.clone(), refusal.clone());
		async move {
			match (&*refusal, sender) {
				(Some(no), _) => Ok(no.answer(&session.host)),
				(None, Some(sender)) => session.pass(request, sender).await,
				(None, None) => Ok(No::Unreachable.answer(&session.host)),
			}
		}
	});
	let io = TokioIo::new(client);
	if is_2 {
		let serving = server::conn::http2::Builder::new(TokioExecutor::new())
			.timer(TokioTimer::new())
			.max_header_list_size(LONGEST_HEADERS)
			.serve_connection(io, service);
		let mut serving = std::pin::pin!(serving);
		tokio::select! {
			ended = &mut serving => return ended.map_err(io::Error::other),
			() = gone.notified() => serving.as_mut().graceful_shutdown(),
		}
		timeout(GOODBYE, serving).await?.map_err(io::Error::other)
	} else {
		let serving = server::conn::http1::Builder::new()
			.timer(TokioTimer::new())
			.preserve_header_case(true)
			.serve_connection(io, service)
			.with_upgrades();
		let mut serving = std::pin::pin!(serving);
		tokio::select! {
			ended = &mut serving => ended.map_err(io::Error::other)?,
			() = gone.notified() => {
				serving.as_mut().graceful_shutdown();
				timeout(GOODBYE, serving).await?.map_err(io::Error::other)?;
			}
		}
		let websocket = (session.websocket.lock())
			.unwrap_or_else(PoisonError::into_inner)
			.take();
		if let Some(websocket) = websocket {
			websocket.await?;
		}
		Ok(())
	}
}

/// Starts the TLS with the host, whose certificate has to be good for its name.
async fn greet(
	keys: &Keys,
	host: &str,
	offered: Vec<Vec<u8>>,
	server: tokio::net::TcpStream,
) -> io::Result<TlsStream<tokio::net::TcpStream>> {
	let name = ServerName::try_from(host.to_owned()).map_err(io::Error::other)?;
	let mut config = ClientConfig::builder_with_provider(provider())
		.with_safe_default_protocol_versions()
		.map_err(io::Error::other)?
		.with_root_certificates(keys.roots.clone())
		.with_no_client_auth();
	config.alpn_protocols = offered;
	timeout(
		GREETING,
		TlsConnector::from(Arc::new(config)).connect(name, server),
	)
	.await?
}

type ToHost = Either<Full<Bytes>, Ahead>;
type ToTask = Either<Full<Bytes>, Clean>;

#[derive(Clone)]
enum Sender {
	One(Arc<tokio::sync::Mutex<client::conn::http1::SendRequest<ToHost>>>),
	Two(client::conn::http2::SendRequest<ToHost>),
}

impl Sender {
	/// `gone` is told when the host leaves.
	async fn new(
		stream: TlsStream<tokio::net::TcpStream>,
		is_2: bool,
		gone: Arc<Notify>,
	) -> hyper::Result<Self> {
		let io = TokioIo::new(stream);
		if is_2 {
			let (sender, connection) = client::conn::http2::Builder::new(TokioExecutor::new())
				.timer(TokioTimer::new())
				.max_header_list_size(LONGEST_HEADERS)
				.handshake(io)
				.await?;
			tokio::spawn(async move {
				// Why it ended is known by who was waiting for an answer.
				let _ = connection.await;
				gone.notify_one();
			});
			Ok(Self::Two(sender))
		} else {
			let (sender, connection) = client::conn::http1::Builder::new()
				.preserve_header_case(true)
				.handshake(io)
				.await?;
			tokio::spawn(async move {
				let _ = connection.with_upgrades().await;
				gone.notify_one();
			});
			Ok(Self::One(Arc::new(tokio::sync::Mutex::new(sender))))
		}
	}

	async fn send(self, request: Request<ToHost>) -> hyper::Result<Response<Incoming>> {
		match self {
			Self::One(sender) => {
				let mut sender = sender.lock().await;
				sender.ready().await?;
				sender.send_request(request).await
			}
			Self::Two(mut sender) => {
				sender.ready().await?;
				sender.send_request(request).await
			}
		}
	}
}

impl Session {
	/// One request and its answer. An error closes the connection, which a program knows to try again.
	async fn pass(
		&self,
		request: Request<Incoming>,
		sender: Sender,
	) -> Result<Response<ToTask>, hyper::Error> {
		let (request, upgrade) = match self.prepare(request).await {
			Ok(prepared) => prepared,
			Err(no) => return Ok(no.answer(&self.host)),
		};
		let method = request.method().clone();
		let mut answer = sender.send(request).await?;
		if let Some(upgrade) = upgrade
			&& answer.status() == StatusCode::SWITCHING_PROTOCOLS
		{
			let host = hyper::upgrade::on(&mut answer);
			let joined = tokio::spawn(websocket::join(upgrade, host, self.forms.clone()));
			*self
				.websocket
				.lock()
				.unwrap_or_else(PoisonError::into_inner) = Some(joined);
		}
		Ok(self
			.clean(answer, &method)
			.unwrap_or_else(|no| no.answer(&self.host)))
	}

	/// The request as the host has to see it, and the other protocol that it asks for.
	async fn prepare(
		&self,
		mut request: Request<Incoming>,
	) -> Result<(Request<ToHost>, Option<hyper::upgrade::OnUpgrade>), No> {
		if request.method() == Method::CONNECT {
			return Err(No::Ambiguous);
		}
		self.check_host(&request)?;
		let headers = request.headers();
		let is_websocket = request.version() == Version::HTTP_11
			&& request.method() == Method::GET
			&& (headers.get(header::UPGRADE))
				.is_some_and(|to| to.as_bytes().eq_ignore_ascii_case(b"websocket"));
		let upgrade = is_websocket.then(|| hyper::upgrade::on(&mut request));

		let (mut parts, body) = request.into_parts();
		let headers = &mut parts.headers;
		let takes_trailers = (headers.get(header::TE)).is_some_and(|te| te == "trailers");
		remove_between_hops(headers);
		for name in [
			header::HOST,
			header::CONTENT_LENGTH,
			header::EXPECT,
			// An answer that comes compressed, or in the pieces that the task says, can't be cleaned.
			header::ACCEPT_ENCODING,
			header::RANGE,
			header::IF_RANGE,
			header::SEC_WEBSOCKET_EXTENSIONS,
			HeaderName::from_static("grpc-accept-encoding"),
		] {
			headers.remove(name);
		}
		headers.insert(
			header::ACCEPT_ENCODING,
			HeaderValue::from_static("identity"),
		);

		let mut placing = Placing::new(&self.keys);
		let is_said = say_who_asks(headers);
		placing.in_headers(headers).map_err(|_| No::DoesNotFit)?;
		let address = parts.uri.path_and_query().map_or("/", |it| it.as_str());
		let new = (!is_said).then(|| placing.in_address(address)).flatten();
		let address = new.as_ref().map_or(address, |new| new.as_str()).to_owned();
		let looks_in_body = !is_said && new.is_none();

		if parts.version == Version::HTTP_2 {
			if takes_trailers {
				parts
					.headers
					.insert(header::TE, HeaderValue::from_static("trailers"));
			}
			parts.uri = (Uri::builder().scheme("https").authority(&*self.host))
				.path_and_query(address)
				.build()
				.map_err(|_| No::DoesNotFit)?;
		} else {
			let host = HeaderValue::from_str(&self.host).map_err(|_| No::NotThatHost)?;
			parts.headers.insert(header::HOST, host);
			if is_websocket {
				let upgrade = HeaderValue::from_static("upgrade");
				parts.headers.insert(header::CONNECTION, upgrade);
				let websocket = HeaderValue::from_static("websocket");
				parts.headers.insert(header::UPGRADE, websocket);
			}
			parts.uri = address.parse().map_err(|_| No::DoesNotFit)?;
		}

		let body = match BodyKind::of(&parts.headers).filter(|_| looks_in_body) {
			Some(kind) => read_body(body, kind, &mut placing).await?,
			None => Either::Right(Ahead::from(body)),
		};
		if let Some(ring) = &self.ring {
			placing.used.sort();
			placing.used.dedup();
			placing.used.iter().for_each(|key| ring.used(*key));
		}
		Ok((Request::from_parts(parts, body), upgrade))
	}

	/// What the request says that it is for has to be who the connection is with.
	fn check_host(&self, request: &Request<Incoming>) -> Result<(), No> {
		let fits = |said: &str| {
			let name = said.strip_suffix(":443").unwrap_or(said);
			name.eq_ignore_ascii_case(&self.host)
		};
		let mut hosts = request.headers().get_all(header::HOST).iter();
		let (host, other) = (hosts.next(), hosts.next());
		let authority = request.uri().authority().map(|it| it.as_str());
		let host_fits = host.is_none_or(|host| host.to_str().is_ok_and(fits));
		if other.is_some()
			|| !host_fits
			|| !authority.is_none_or(fits)
			|| (host.is_none() && authority.is_none())
		{
			return Err(No::NotThatHost);
		}
		Ok(())
	}

	fn clean(&self, answer: Response<Incoming>, method: &Method) -> Result<Response<ToTask>, No> {
		let (mut parts, body) = answer.into_parts();
		let switches = parts.status == StatusCode::SWITCHING_PROTOCOLS;
		let (connection, upgrade) = (
			parts.headers.get(header::CONNECTION).cloned(),
			parts.headers.get(header::UPGRADE).cloned(),
		);
		let encoding = parts.headers.get_all(header::CONTENT_ENCODING).iter();
		let has_body = *method != Method::HEAD
			&& ![StatusCode::NO_CONTENT, StatusCode::NOT_MODIFIED].contains(&parts.status)
			&& !switches;
		if has_body
			&& encoding
				.into_iter()
				.any(|it| !it.as_bytes().eq_ignore_ascii_case(b"identity"))
			|| parts.headers.contains_key(header::SEC_WEBSOCKET_EXTENSIONS)
		{
			return Err(No::Compressed);
		}
		remove_between_hops(&mut parts.headers);
		if switches {
			for (name, value) in [(header::CONNECTION, connection), (header::UPGRADE, upgrade)] {
				if let Some(value) = value {
					parts.headers.insert(name, value);
				}
			}
		}
		parts.extensions.remove::<ReasonPhrase>();
		if parts.version < Version::HTTP_11 {
			parts.version = Version::HTTP_11;
		}
		self.forms.cover_headers(&mut parts.headers);
		let is_grpc = (parts.headers.get(header::CONTENT_TYPE))
			.is_some_and(|kind| kind.as_bytes().starts_with(b"application/grpc"));
		let body = Clean {
			inner: body,
			cleaner: Cleaner::new(self.forms.clone()),
			forms: self.forms.clone(),
			messages: is_grpc.then(Messages::default),
			trailers: None,
			is_over: false,
		};
		Ok(Response::from_parts(parts, Either::Right(body)))
	}
}

impl Forms {
	fn cover_headers(&self, headers: &mut HeaderMap) {
		for value in headers.values_mut() {
			let mut text = value.as_bytes().to_vec();
			if self.cover(&mut text) {
				// Asterisks fit wherever the value did.
				*value = HeaderValue::from_bytes(&text).unwrap_or(HeaderValue::from_static("*"));
			}
		}
	}
}

impl No {
	fn answer(&self, host: &str) -> Response<ToTask> {
		let (status, text) = match self {
			Self::Missing => (
				StatusCode::SERVICE_UNAVAILABLE,
				"the storage of this computer didn't give the key of",
			),
			Self::NotThatHost => (
				StatusCode::MISDIRECTED_REQUEST,
				"the request is for another host, and the connection is with",
			),
			Self::Ambiguous => (StatusCode::BAD_REQUEST, "this is not a clear request for"),
			Self::DoesNotFit => (
				StatusCode::BAD_GATEWAY,
				"the key can't be written there in a request for",
			),
			Self::Compressed => (
				StatusCode::BAD_GATEWAY,
				"what came was compressed, and a key could be in it. It is from",
			),
			Self::Unreachable => (
				StatusCode::BAD_GATEWAY,
				"there is no connection with a certificate that is good for",
			),
		};
		let text = format!("The wall of this task: {text} {host}.\n");
		let mut answer = Response::new(Either::Left(Full::new(text.into())));
		*answer.status_mut() = status;
		let kind = HeaderValue::from_static("text/plain");
		answer.headers_mut().insert(header::CONTENT_TYPE, kind);
		answer
	}
}

/// What is only of this connection, and the headers that it says that are.
fn remove_between_hops(headers: &mut HeaderMap) {
	let named: Vec<HeaderName> = (headers.get_all(header::CONNECTION).iter())
		.filter_map(|value| value.to_str().ok())
		.flat_map(|value| value.split(','))
		.filter_map(|name| name.trim().parse().ok())
		// Taking this one away would change what is asked.
		.filter(|name| *name != header::AUTHORIZATION)
		.collect();
	let known = [
		header::CONNECTION,
		header::PROXY_AUTHENTICATE,
		header::PROXY_AUTHORIZATION,
		header::TE,
		header::TRANSFER_ENCODING,
		header::UPGRADE,
		HeaderName::from_static("keep-alive"),
		HeaderName::from_static("proxy-connection"),
	];
	for name in named.into_iter().chain(known) {
		headers.remove(name);
	}
}

/// Reads a body to put the values in it. One that is too long goes as it is.
async fn read_body(
	mut body: Incoming,
	kind: BodyKind,
	placing: &mut Placing<'_>,
) -> Result<ToHost, No> {
	let mut read = Vec::new();
	let mut trailers = None;
	while let Some(frame) = body.frame().await {
		match frame.map_err(|_| No::Ambiguous)?.into_data() {
			Ok(data) => read.extend_from_slice(&data),
			Err(frame) => trailers = frame.into_trailers().ok(),
		}
		if read.len() > LONGEST_BODY {
			return Ok(Either::Right(Ahead {
				first: Some(read.into()),
				trailers,
				rest: Some(body),
			}));
		}
	}
	let read = match placing.in_body(kind, &read) {
		Some(new) => Bytes::copy_from_slice(&new),
		None => read.into(),
	};
	Ok(match trailers {
		None => Either::Left(Full::new(read)),
		Some(_) => Either::Right(Ahead {
			first: Some(read),
			trailers,
			rest: None,
		}),
	})
}

/// A body of which something was already read.
struct Ahead {
	first: Option<Bytes>,
	rest: Option<Incoming>,
	trailers: Option<HeaderMap>,
}

impl From<Incoming> for Ahead {
	fn from(rest: Incoming) -> Self {
		Self {
			first: None,
			rest: Some(rest),
			trailers: None,
		}
	}
}

impl Body for Ahead {
	type Data = Bytes;
	type Error = hyper::Error;

	fn poll_frame(
		mut self: Pin<&mut Self>,
		context: &mut Context,
	) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
		if let Some(first) = self.first.take() {
			return Poll::Ready(Some(Ok(Frame::data(first))));
		}
		if let Some(rest) = &mut self.rest {
			return Pin::new(rest).poll_frame(context);
		}
		Poll::Ready(self.trailers.take().map(|it| Ok(Frame::trailers(it))))
	}

	fn is_end_stream(&self) -> bool {
		self.first.is_none()
			&& self.trailers.is_none()
			&& self.rest.as_ref().is_none_or(Body::is_end_stream)
	}

	fn size_hint(&self) -> SizeHint {
		let first = self.first.as_ref().map_or(0, |first| first.len() as u64);
		let rest = match &self.rest {
			Some(rest) => rest.size_hint(),
			None => SizeHint::with_exact(0),
		};
		let mut hint = SizeHint::new();
		hint.set_lower(first + rest.lower());
		if let Some(upper) = rest.upper() {
			hint.set_upper(first + upper);
		}
		hint
	}
}

/// What a host answers, without the values.
struct Clean {
	inner: Incoming,
	cleaner: Cleaner,
	forms: Arc<Forms>,
	/// In gRPC, where each message ends: the last letters of one don't wait for the next.
	messages: Option<Messages>,
	trailers: Option<HeaderMap>,
	is_over: bool,
}

#[derive(Default)]
struct Messages {
	head: Vec<u8>,
	left: usize,
}

impl Clean {
	fn feed(&mut self, mut piece: &[u8]) -> Result<Vec<u8>, BrokenAnswer> {
		let Some(messages) = &mut self.messages else {
			return Ok(self.cleaner.feed(piece));
		};
		let mut out = Vec::new();
		while !piece.is_empty() {
			if messages.left > 0 {
				let (now, rest) = piece.split_at(messages.left.min(piece.len()));
				out.extend(self.cleaner.feed(now));
				messages.left -= now.len();
				if messages.left == 0 {
					out.extend(self.cleaner.finish());
				}
				piece = rest;
				continue;
			}
			messages.head.push(piece[0]);
			piece = &piece[1..];
			if let [flags, length @ ..] = &*messages.head
				&& let Ok(length) = <[u8; 4]>::try_from(length)
			{
				if flags & 1 != 0 {
					return Err(BrokenAnswer);
				}
				messages.left = u32::from_be_bytes(length) as usize;
				out.append(&mut messages.head);
			}
		}
		Ok(out)
	}
}

#[derive(Debug)]
struct BrokenAnswer;

impl std::fmt::Display for BrokenAnswer {
	fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
		out.write_str("the answer can't be cleaned")
	}
}

impl std::error::Error for BrokenAnswer {}

impl Body for Clean {
	type Data = Bytes;
	type Error = BrokenAnswer;

	fn poll_frame(
		mut self: Pin<&mut Self>,
		context: &mut Context,
	) -> Poll<Option<Result<Frame<Bytes>, BrokenAnswer>>> {
		loop {
			if self.is_over {
				return Poll::Ready(self.trailers.take().map(|it| Ok(Frame::trailers(it))));
			}
			let frame = std::task::ready!(Pin::new(&mut self.inner).poll_frame(context));
			let out = match frame {
				Some(Ok(frame)) => match frame.into_data() {
					Ok(data) => self.feed(&data)?,
					Err(frame) => {
						if let Ok(mut trailers) = frame.into_trailers() {
							self.forms.cover_headers(&mut trailers);
							self.trailers = Some(trailers);
						}
						continue;
					}
				},
				Some(Err(_)) => {
					self.is_over = true;
					self.trailers = None;
					return Poll::Ready(Some(Err(BrokenAnswer)));
				}
				None => {
					self.is_over = true;
					self.cleaner.finish()
				}
			};
			if !out.is_empty() {
				return Poll::Ready(Some(Ok(Frame::data(out.into()))));
			}
		}
	}

	fn is_end_stream(&self) -> bool {
		let nothing_comes =
			self.is_over || (self.inner.is_end_stream() && self.cleaner.held() == 0);
		nothing_comes && self.trailers.is_none()
	}

	/// What is covered is as long as what was there.
	fn size_hint(&self) -> SizeHint {
		let held = self.cleaner.held() as u64;
		let inner = self.inner.size_hint();
		let mut hint = SizeHint::new();
		if self.messages.is_none() {
			hint.set_lower(held + inner.lower());
			if let Some(upper) = inner.upper() {
				hint.set_upper(held + upper);
			}
		}
		hint
	}
}

/// What the task said before we knew who it was for, and then the connection.
struct Prefixed {
	first: Vec<u8>,
	read: usize,
	stream: tokio::net::TcpStream,
}

impl AsyncRead for Prefixed {
	fn poll_read(
		mut self: Pin<&mut Self>,
		context: &mut Context,
		buffer: &mut ReadBuf,
	) -> Poll<io::Result<()>> {
		let left = &self.first[self.read..];
		if left.is_empty() {
			return Pin::new(&mut self.stream).poll_read(context, buffer);
		}
		let count = left.len().min(buffer.remaining());
		buffer.put_slice(&left[..count]);
		self.read += count;
		Poll::Ready(Ok(()))
	}
}

impl AsyncWrite for Prefixed {
	fn poll_write(
		mut self: Pin<&mut Self>,
		context: &mut Context,
		bytes: &[u8],
	) -> Poll<io::Result<usize>> {
		Pin::new(&mut self.stream).poll_write(context, bytes)
	}

	fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<io::Result<()>> {
		Pin::new(&mut self.stream).poll_flush(context)
	}

	fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<io::Result<()>> {
		Pin::new(&mut self.stream).poll_shutdown(context)
	}
}
