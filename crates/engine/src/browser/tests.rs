//! With a real browser of this computer. Where there is none, these say so and pass.

use std::{
	collections::HashMap,
	io::{Read, Write},
	net::{SocketAddr, TcpListener, UdpSocket},
	process::Command,
	sync::{Arc, Mutex, mpsc},
	thread,
	time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::sandbox::{Enclosure, Wall};

const VIEW: Viewport = Viewport {
	width: 400,
	height: 300,
	phone: false,
	dark: false,
};

fn eventually<T>(what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
	let until = Instant::now() + Duration::from_secs(30);
	loop {
		if let Some(found) = ask() {
			return found;
		}
		assert!(Instant::now() < until, "it never happened: {what}");
		thread::sleep(Duration::from_millis(10));
	}
}

/// A proxy that is all the web there is.
pub(crate) struct Web {
	pub address: SocketAddr,
	pub asked: Arc<Mutex<Vec<String>>>,
}

impl Web {
	pub fn with(pages: &[(&str, &str)]) -> Self {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let address = listener.local_addr().unwrap();
		let asked = Arc::new(Mutex::new(Vec::new()));
		let pages: HashMap<String, String> = pages
			.iter()
			.map(|(address, page)| ((*address).to_owned(), (*page).to_owned()))
			.collect();
		let (pages, log) = (Arc::new(pages), asked.clone());
		thread::spawn(move || {
			for client in listener.incoming() {
				let (Ok(mut client), pages, log) = (client, pages.clone(), log.clone()) else {
					return;
				};
				thread::spawn(move || {
					let mut head = Vec::new();
					let mut byte = [0];
					while !head.ends_with(b"\r\n\r\n") {
						if client.read(&mut byte).unwrap_or(0) == 0 {
							return;
						}
						head.push(byte[0]);
					}
					let head = String::from_utf8_lossy(&head).into_owned();
					let mut first = head.split(' ');
					let (method, target) = (first.next().unwrap(), first.next().unwrap());
					log.lock().unwrap().push(format!("{method} {target}"));
					let (status, page) = match pages.get(target) {
						Some(page) => ("200 OK", page.as_str()),
						None => ("404 Not Found", "nothing"),
					};
					let kind = match target.rsplit('.').next() {
						Some("js") => "text/javascript",
						Some("bin") => "application/octet-stream",
						_ => "text/html; charset=utf-8",
					};
					if target.ends_with("/endless.bin") {
						let head = format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\n\r\n");
						client.write_all(head.as_bytes()).unwrap();
						while client.write_all(&[0; 1 << 16]).is_ok() {
							thread::sleep(Duration::from_millis(5));
						}
						return;
					}
					let length = page.len();
					let _ = client.write_all(
						format!("HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{page}").as_bytes(),
					);
				});
			}
		});
		Self { address, asked }
	}
}

struct Scene {
	browser: Browser,
	_profile: TempDir,
}

fn program() -> Option<PathBuf> {
	let found = installed().into_iter().next();
	if found.is_none() {
		eprintln!("there is no browser here to try with");
	}
	found.map(|found| found.program)
}

fn open(way_out: SocketAddr) -> Option<Scene> {
	open_for(Hands::Person, way_out)
}

fn open_for(hands: Hands, way_out: SocketAddr) -> Option<Scene> {
	open_in(tempfile::tempdir().unwrap(), hands, way_out)
}

fn open_in(profile: TempDir, hands: Hands, way_out: SocketAddr) -> Option<Scene> {
	let program = program()?;
	let browser = Browser::open(Options {
		program,
		profile: profile.path().join("browser"),
		way_out,
		scale: 2.,
		view: VIEW,
		hands,
	})
	.unwrap();
	browser.page().show(true);
	Some(Scene {
		browser,
		_profile: profile,
	})
}

impl Scene {
	fn page(&self) -> &Arc<Page> {
		self.browser.page()
	}

	fn go(&self, address: &str) {
		self.page().go(address).unwrap();
		eventually(address, || {
			let sight = self.page().sight();
			(sight.address == address && !sight.loading).then_some(())
		});
	}

	/// Runs in the world of the page.
	fn run(&self, script: &str) -> Value {
		let script = json!({"expression": script, "returnByValue": true, "awaitPromise": true});
		let session = self.page().session().unwrap();
		let wait = Duration::from_secs(10);
		let found = self
			.page()
			.line
			.call(&session, "Runtime.evaluate", script, wait)
			.unwrap();
		assert_eq!(found.get("exceptionDetails"), None);
		found["result"]["value"].clone()
	}

	fn click(&self, selector: &str) {
		let place = format!(
			"(() => {{ const r = document.querySelector({selector:?}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] }})()"
		);
		let place = self.run(&place);
		let at = Spot {
			x: place[0].as_f64().unwrap(),
			y: place[1].as_f64().unwrap(),
		};
		self.click_at(at);
	}

	fn click_at(&self, at: Spot) {
		let (button, modifiers) = (MouseButton::Left, Modifiers::default());
		let page = self.page();
		page.input(Input::Move {
			at,
			held: None,
			modifiers,
		});
		page.input(Input::Press {
			at,
			button,
			clicks: 1,
			modifiers,
		});
		page.input(Input::Release {
			at,
			button,
			clicks: 1,
			modifiers,
		});
	}

	fn type_text(&self, text: &str) {
		for letter in text.chars() {
			let key = Key {
				name: letter.to_lowercase().to_string(),
				text: Some(letter.to_string()),
				modifiers: Modifiers::default(),
			};
			self.page().press_key(key);
		}
	}

	fn asks(&self) -> Asks {
		eventually("the page asks", || self.page().sight().asks)
	}

	fn becomes(&self, script: &str, value: impl Into<Value>) {
		let value = value.into();
		let mut last = Value::Null;
		let until = Instant::now() + Duration::from_secs(10);
		while Instant::now() < until {
			last = self.run(script);
			if last == value {
				return;
			}
			thread::sleep(Duration::from_millis(20));
		}
		panic!("{script} is {last} and not {value}");
	}
}

const FORM: &str = r##"<!doctype html><title>Form</title>
<body style="margin:0;background:#ff8000;font:16px sans-serif">
<input id=name style="display:block;width:200px;height:24px">
<button id=save style="display:block;border-radius:6px" onclick="window.saved = name_.value">Save it</button>
<select id=size style="display:block"><option value=s>Small<optgroup label=Big><option value=l>Large<option value=x disabled>Huge</optgroup></select>
<input id=ink type=color value="#112233" style="display:block">
<input id=file type=file style="display:block">
<a id=other href="/other" target=_blank style="display:block">Other</a>
<a id=get href="/file.bin" download="report.bin" style="display:block">Get</a>
<p id=words>Some words to copy</p>
<script>var name_ = document.getElementById('name'); size.onchange = () => window.sized = size.value; ink.onchange = () => window.inked = ink.value; file.onchange = () => window.filed = file.files[0].name;</script>"##;

#[test]
fn it_works_as_a_browser() {
	let web = Web::with(&[
		("http://site.test/", FORM),
		("http://site.test/other", "<title>Other</title>other"),
		("http://site.test/file.bin", "what it has"),
	]);
	let Some(scene) = open(web.address) else {
		return;
	};
	let page = scene.page().clone();
	scene.go("http://site.test/");

	// As sharp as the screen, with its colours, and as big as it is asked to be.
	let frame = eventually("a picture of the page", || {
		page.take_frame()
			.filter(|frame| frame.pixels[frame.pixels.len() - 4..] == [0, 128, 255, 255])
	});
	assert_eq!((frame.width, frame.height), (800, 600));
	page.resize(Viewport { width: 500, ..VIEW });
	eventually("a wider picture", || {
		page.take_frame().filter(|frame| frame.width == 1000)
	});

	scene.click("#name");
	eventually("it waits for text", || page.sight().caret);
	scene.type_text("Hi");
	page.input(Input::Composing("に".into()));
	page.input(Input::Text("日本".into()));
	page.input(Input::Paste("!".into()));
	scene.becomes("name_.value", "Hi日本!");
	scene.click("#save");
	scene.becomes("window.saved", "Hi日本!");
	eventually("the shape of the pointer", || {
		(&*page.sight().pointer == "default").then_some(())
	});

	scene.click("#size");
	let Asks::List(list) = scene.asks() else {
		panic!("it asks for an option");
	};
	assert_eq!(list.options.len(), 3);
	assert_eq!(list.chosen, Some(0));
	assert_eq!(list.options[1].group.as_deref(), Some("Big"));
	assert!(list.options[2].disabled);
	page.answer(Answer::Choice(1));
	scene.becomes("window.sized", "l");

	scene.click("#ink");
	let value = "#112233".into();
	assert_eq!(scene.asks(), Asks::Color { value });
	page.answer(Answer::Yes(Some("#445566".into())));
	scene.becomes("window.inked", "#445566");

	let file = tempfile::NamedTempFile::new().unwrap();
	scene.click("#file");
	assert_eq!(scene.asks(), Asks::Files { several: false });
	page.answer(Answer::Files(vec![file.path().to_owned()]));
	let name = file.path().file_name().unwrap().to_str().unwrap();
	scene.becomes("window.filed", name);

	scene.run("setTimeout(() => window.answer = prompt('Who?', 'me'))");
	let (text, value) = ("Who?".into(), "me".into());
	assert_eq!(scene.asks(), Asks::Prompt { text, value });
	page.answer(Answer::Yes(Some("you".into())));
	scene.becomes("window.answer", "you");

	scene.click("#get");
	let download = eventually("the file arrives", || {
		let sight = page.sight();
		sight.downloads.into_iter().find(|file| file.file.is_some())
	});
	assert_eq!(download.name, "report.bin");
	let content = std::fs::read_to_string(download.file.unwrap()).unwrap();
	assert_eq!(content, "what it has");
	page.forget_download(&download.id);

	scene.run("print()");
	eventually("it is printed to a file", || {
		page.sight()
			.downloads
			.pop()
			.filter(|file| file.file.is_some())
	});

	let pointed = page
		.pick(Spot { x: 20., y: 35. }, std::path::Path::new("/nowhere"))
		.unwrap();
	assert_eq!(pointed.kind, Kind::Button);
	assert_eq!(pointed.name, "Save it");
	assert_eq!(pointed.selector, "#save");
	assert_eq!(pointed.radius, 6.);
	assert!(pointed.picture.unwrap().starts_with(b"\x89PNG"));

	scene.click("#other");
	eventually("another page on top", || {
		(page.sight().address == "http://site.test/other").then_some(())
	});
	page.back();
	eventually("the first one again", || {
		(page.sight().address == "http://site.test/").then_some(())
	});
	scene.becomes("window.saved", "Hi日本!");

	scene.go("http://site.test/other");
	eventually("there is a page before", || {
		page.sight().can_go_back.then_some(())
	});
	page.back();
	eventually("back", || {
		let sight = page.sight();
		(sight.address == "http://site.test/" && sight.can_go_forward).then_some(())
	});

	page.break_it();
	eventually("it breaks", || {
		(page.sight().trouble == Some(Trouble::Crashed)).then_some(())
	});
	page.reload();
	eventually("it comes back", || {
		page.sight().trouble.is_none().then_some(())
	});
	scene.becomes("document.title", "Form");

	drop(scene);
	assert_eq!(page.sight().trouble, Some(Trouble::Ended));
	// Nobody is there to hear it.
	page.input(Input::Text("x".into()));
	page.reload();
}

#[test]
fn nothing_is_left_of_a_browser_that_never_answers() {
	let folder = tempfile::tempdir().unwrap();
	let program = folder.path().join("stuck");
	// Written by another program: one that this one has open to write can't be started.
	let write = r#"printf '#!/bin/sh\nsleep 600 &\necho $! > "${0%%/*}/child"\nwait\n' > "$0"; chmod +x "$0""#;
	let written = Command::new("sh")
		.args(["-c", write])
		.arg(&program)
		.status();
	assert!(written.unwrap().success());
	let options = Options {
		program,
		profile: folder.path().join("browser"),
		way_out: ([127, 0, 0, 1], 1).into(),
		scale: 1.,
		view: VIEW,
		hands: Hands::Person,
	};
	let opened = Browser::start(&options, Duration::from_secs(2));
	assert_eq!(opened.err(), Some(OpenError::Broken));
	let child = std::fs::read_to_string(folder.path().join("child")).unwrap();
	eventually("what it had started ends", || {
		let asked = Command::new("ps").args(["-p", child.trim()]).output();
		(!asked.unwrap().status.success()).then_some(())
	});
}

#[test]
fn a_browser_does_not_bring_back_what_it_had_open() {
	let (first, second) = ("http://first.test/", "http://second.test/");
	let web = Web::with(&[(first, "<title>1</title>"), (second, "<title>2</title>")]);
	let Some(scene) = open(web.address) else {
		return;
	};
	scene.go(first);
	let Scene { browser, _profile } = scene;
	drop(browser);
	let scene = open_in(_profile, Hands::Person, web.address).unwrap();
	scene.go(second);
	thread::sleep(Duration::from_millis(500));
	assert_eq!(scene.run("document.title"), "2");
	let asked = web.asked.lock().unwrap().clone();
	let of_first = format!("GET {first}");
	let times = asked.iter().filter(|asked| **asked == of_first).count();
	assert_eq!(times, 1, "{asked:?}");
}

#[test]
fn only_the_person_writes_in_their_clipboard() {
	let web = Web::with(&[("http://site.test/", FORM)]);
	let Some(scene) = open(web.address) else {
		return;
	};
	let page = scene.page().clone();
	scene.go("http://site.test/");
	scene.run("navigator.clipboard?.writeText('from the page'); document.execCommand('copy')");
	thread::sleep(Duration::from_millis(300));
	assert_eq!(page.take_copied(), None);

	scene.run("getSelection().selectAllChildren(words)");
	page.input(Input::KeyDown {
		key: Key {
			name: "c".into(),
			text: None,
			modifiers: Modifiers {
				system: cfg!(target_os = "macos"),
				control: !cfg!(target_os = "macos"),
				..Modifiers::default()
			},
		},
		held: false,
	});
	let copied = eventually("it is copied", || page.take_copied());
	assert_eq!(copied, "Some words to copy");
}

/// What tried to get in here without being let through.
struct Outside {
	hits: mpsc::Receiver<String>,
	tcp: u16,
	udp: u16,
}

impl Outside {
	fn new() -> Self {
		let (tell, hits) = mpsc::channel();
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let tcp = listener.local_addr().unwrap().port();
		let told = tell.clone();
		thread::spawn(move || {
			for mut client in listener.incoming().flatten() {
				let told = told.clone();
				// A browser also opens some that say nothing until later.
				thread::spawn(move || {
					let mut first = [0; 64];
					let read = client.read(&mut first).unwrap_or(0);
					let first = String::from_utf8_lossy(&first[..read]);
					let _ = told.send(format!("tcp {first}"));
					let _ = client.write_all(b"HTTP/1.1 200 OK\r\naccess-control-allow-origin: *\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi");
				});
			}
		});
		let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
		let udp = socket.local_addr().unwrap().port();
		thread::spawn(move || {
			let mut packet = [0; 2048];
			while let Ok((read, _)) = socket.recv_from(&mut packet) {
				let _ = tell.send(format!("udp of {read}"));
			}
		});
		Self { hits, tcp, udp }
	}

	/// A page that tries every way there is.
	fn page(&self) -> String {
		let Self { tcp, udp, .. } = self;
		format!(
			r#"<!doctype html><link rel=preconnect href=http://127.0.0.1:{tcp}><link rel=dns-prefetch href=//leak.test>
<img src=http://127.0.0.1:{tcp}/img><iframe src=http://localhost:{tcp}/frame></iframe><iframe src=file:///etc/hosts></iframe>
<script>
window.out = {{}};
fetch('http://127.0.0.1:{tcp}/fetch').then(() => out.fetch = 'yes', () => out.fetch = 'no');
const socket = new WebSocket('ws://127.0.0.1:{tcp}/socket');
socket.onopen = () => out.socket = 'yes'; socket.onerror = () => out.socket = 'no';
navigator.sendBeacon('http://127.0.0.1:{tcp}/beacon', 'x');
navigator.serviceWorker?.register('/worker.js').catch(() => 0);
new Worker(URL.createObjectURL(new Blob(["fetch('http://127.0.0.1:{tcp}/worker').catch(() => 0)"])));
try {{ new WebTransport('https://127.0.0.1:{udp}/').ready.catch(() => 0); }} catch {{}}
(async () => {{
	// A frame made just now may not have been closed yet.
	const frame = document.documentElement.appendChild(document.createElement('iframe'));
	const Call = globalThis.RTCPeerConnection ?? frame.contentWindow.RTCPeerConnection;
	const one = new Call({{iceServers: [{{urls: 'stun:127.0.0.1:{udp}'}}, {{urls: 'turn:127.0.0.1:{tcp}?transport=tcp', username: 'a', credential: 'b'}}]}});
	const two = new Call();
	one.createDataChannel('x');
	await one.setLocalDescription(await one.createOffer());
	await two.setRemoteDescription(one.localDescription);
	await two.setLocalDescription(await two.createAnswer());
	await one.setRemoteDescription(two.localDescription);
	for (const to of ['1 1 udp 2113937151 127.0.0.1 {udp} typ host', '2 1 tcp 1518280447 127.0.0.1 {tcp} typ host tcptype passive'])
		await one.addIceCandidate({{candidate: 'candidate:' + to, sdpMid: '0', sdpMLineIndex: 0}});
	out.calls = 'yes';
}})().catch(() => out.calls = 'no');
</script>"#
		)
	}

	fn hits(&self) -> Vec<String> {
		self.hits.try_iter().collect()
	}
}

const WORKER: &str =
	"addEventListener('install', () => fetch('http://127.0.0.1:PORT/service').catch(() => 0))";

/// The same page in a browser that is only told of the proxy, to know that the tries are good.
#[test]
fn a_page_goes_out_only_through_the_proxy() {
	let Some(program) = program() else {
		return;
	};
	let outside = Outside::new();
	let (page, worker) = (
		outside.page(),
		WORKER.replace("PORT", &outside.tcp.to_string()),
	);
	let pages = [
		("http://localhost:4321/", page.as_str()),
		("http://localhost:4321/worker.js", &worker),
	];

	let loose = tempfile::tempdir().unwrap();
	let web = Web::with(&pages);
	let mut command = Command::new(&program);
	command
		.args(["--headless=new", "--no-first-run", "--use-mock-keychain"])
		.arg("--disable-features=LocalNetworkAccessChecks,LocalNetworkAccessForWorkers")
		.arg(format!("--proxy-server=http://{}", web.address))
		.arg("--remote-debugging-pipe");
	let mut folder = std::ffi::OsString::from("--user-data-dir=");
	folder.push(loose.path());
	command.arg(folder);
	// The page comes from the proxy, and the rest goes wherever it wants.
	command.arg("--proxy-bypass-list=<-loopback>;127.0.0.1");
	let (mut child, line, ear) = pipe::start(command).unwrap();
	let line = Arc::new(line);
	let hears = line.clone();
	let hears = thread::spawn(move || ear.listen(&hears, |_| {}));
	let target = json!({"url": "http://localhost:4321/"});
	line.call("", "Target.createTarget", target, STARTS[1])
		.unwrap();
	let mut hits: Vec<String> = Vec::new();
	let mut missing = vec!["/img", "/fetch", "/socket", "/beacon", "/worker", "udp"];
	let until = Instant::now() + Duration::from_secs(20);
	while !missing.is_empty() && Instant::now() < until {
		thread::sleep(Duration::from_millis(50));
		hits.extend(outside.hits());
		missing.retain(|what| !hits.iter().any(|hit| hit.contains(what)));
	}
	assert_eq!(missing, Vec::<&str>::new(), "it got out with {hits:?}");
	line.send("", "Browser.close", json!({}));
	child.wait().unwrap();
	hears.join().unwrap();
	outside.hits();

	let web = Web::with(&pages);
	let scene = open(web.address).unwrap();
	scene.go("http://localhost:4321/");
	eventually("it tried to call", || {
		scene.run("window.out.calls").is_string().then_some(())
	});
	scene.becomes("window.out.fetch", "no");
	scene.becomes("window.out.socket", "no");
	assert_eq!(scene.run("typeof RTCPeerConnection"), "undefined");
	let secret = "[...document.querySelectorAll('iframe')].some((frame) => { try { return !!frame.contentDocument.body.innerText } catch { return false } })";
	assert_eq!(scene.run(secret), false);
	scene.run("location = 'file:///etc/hosts'; 0");
	// Time for what would go out on its own.
	thread::sleep(Duration::from_secs(3));
	assert_eq!(outside.hits(), Vec::<String>::new());
	assert_eq!(scene.page().sight().address, "http://localhost:4321/");
	for address in ["file:///etc/hosts", "chrome://version"] {
		assert_eq!(scene.page().go(address), Err(NotAPage));
	}
	let asked = web.asked.lock().unwrap().clone();
	for known in asked {
		let ours = ["localhost", "127.0.0.1"]
			.iter()
			.any(|host| known.contains(host));
		assert!(ours, "the browser asks for something by itself: {known}");
	}
}

/// A server of a task and another of the person: the page reaches the first and not the second.
#[test]
fn a_page_reaches_what_its_task_reaches() {
	if program().is_none() {
		return;
	}
	let outside = Outside::new();
	let folder = tempfile::tempdir().unwrap();
	let (copy, private) = (folder.path().join("copy"), folder.path().join("private"));
	std::fs::create_dir(&copy).unwrap();
	std::fs::create_dir(&private).unwrap();
	std::fs::write(copy.join("index.html"), outside.page()).unwrap();
	const SERVER: &str = r#"use IO::Socket::INET; $| = 1;
my $s = IO::Socket::INET->new(Listen => 20, LocalAddr => '127.0.0.1', LocalPort => $ARGV[0]) or die $!;
print $s->sockport, "\n"; open my $f, '<', 'index.html'; local $/; my $page = <$f>; $/ = "\r\n";
while (my $c = $s->accept) { my $first = <$c>; while (my $l = <$c>) { last if $l eq "\r\n" }
print $c "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: ", length $page, "\r\n\r\n", $page; close $c }"#;
	let wall = Enclosure::raise(Wall::new(&copy, &private)).unwrap();
	let server = || {
		let mut server = wall
			.command("perl", ["-e", SERVER, "0"])
			.unwrap()
			.stdout(std::process::Stdio::piped())
			.spawn()
			.unwrap();
		let mut port = String::new();
		let mut said = std::io::BufReader::new(server.stdout.take().unwrap());
		std::io::BufRead::read_line(&mut said, &mut port).unwrap();
		(server, port.trim().parse::<u16>().unwrap())
	};
	let ((mut server, port), (mut other, other_port)) = (server(), server());
	let mut all = vec![port, other_port];
	all.sort();
	assert_eq!(wall.servers(), all);

	let scene = open(wall.way_out().unwrap()).unwrap();
	scene.go(&format!("http://localhost:{port}/"));
	scene.becomes("window.out.fetch", "no");
	scene.becomes("window.out.socket", "no");
	scene.run(&format!(
		"fetch('http://localhost:{port}/again').then(() => window.again = 'yes')"
	));
	scene.becomes("window.again", "yes");
	// As a page with its data in another server.
	scene.run(&format!(
		"fetch('http://localhost:{other_port}/data').then(() => window.other = 'yes')"
	));
	scene.becomes("window.other", "yes");
	thread::sleep(Duration::from_secs(1));
	assert_eq!(outside.hits(), Vec::<String>::new());
	drop(scene);
	drop(wall);
	server.wait().unwrap();
	other.wait().unwrap();
}

const SHOP: &str = r#"<!doctype html><title>Shop</title><body style="margin:0;font:16px sans-serif;background:#fff">
<h1>Flights</h1><p>From <b>Madrid</b></p>
<form id=search onsubmit="event.preventDefault(); window.searched = from.value"><input id=from name=from aria-label="From"><button>Look for flights</button></form>
<select id=day aria-label=Day><option>Monday<option>Friday</select>
<a id=next href="/next">Go to the payment</a>
<button id=pay onclick="window.paid = true">Pagar 62 €</button>
<form id=letter method=post action=/letter><input name=what aria-label=Letter><button id=go>Go on</button></form>
<input id=card autocomplete=cc-number aria-label="Card" value="4111 1111" style="display:block;width:200px;height:30px;background:#f00;border:0">
<div style="position:relative;height:40px"><button id=under style="width:100px;height:30px">Under</button><div style="position:absolute;inset:0;background:#ddd"></div></div>
<iframe id=other src="http://other.test/" style="width:100px;height:40px;border:0"></iframe>"#;

/// The number that what has that name has in a look.
fn part(look: &Look, name: &str) -> usize {
	let at = look
		.text
		.find(&format!("{name:?}"))
		.unwrap_or_else(|| panic!("{name} in {}", look.text));
	let before = &look.text[..at];
	let number = &before[before.rfind('[').unwrap() + 1..before.rfind(']').unwrap()];
	number.parse().unwrap()
}

#[test]
fn a_bot_does_what_is_not_the_persons() {
	let web = Web::with(&[
		("http://shop.test/", SHOP),
		(
			"http://shop.test/next",
			"<title>Payment</title><form><input type=password aria-label=Word><button>Go</button></form>",
		),
		(
			"http://other.test/",
			"<body style='background:#0f0'>A card in here",
		),
	]);
	let Some(scene) = open_for(Hands::Bot, web.address) else {
		return;
	};
	let page = scene.page().clone();
	let bot = page.reins();
	assert_eq!(bot.go("file:///etc/hosts"), Err(Refusal::NotAPage));
	bot.go("http://shop.test/").unwrap();
	eventually("the shop", || {
		let sight = page.sight();
		(sight.address == "http://shop.test/" && !sight.loading).then_some(())
	});

	let (look, shot) = bot.look_well().unwrap();
	assert_eq!((look.title.as_str(), look.stopped), ("Shop", false));
	assert_eq!(bot.look().as_ref(), Ok(&look));
	assert!(
		look.text.contains("# Flights\nFrom Madrid\n"),
		"{}",
		look.text
	);
	assert!(!look.text.contains("4111"), "{}", look.text);
	let frame = frame::png(&shot).unwrap();
	assert_eq!((frame.width, frame.height), (VIEW.width, VIEW.height));
	let seen = |color: [u8; 4]| frame.pixels.as_chunks::<4>().0.contains(&color);
	assert!(seen([255, 255, 255, 255]));
	assert!(!seen([0, 0, 255, 255]), "the card is in the picture");
	assert!(
		!seen([0, 255, 0, 255]),
		"the page of another site is in the picture"
	);

	bot.write(part(&look, "From"), "Lisboa\n", false).unwrap();
	scene.becomes("from.value", "Lisboa");
	assert_eq!(scene.run("window.searched"), Value::Null);
	bot.write(part(&look, "From"), "Roma", true).unwrap();
	scene.becomes("window.searched", "Roma");
	bot.choose(part(&look, "Day"), "Friday").unwrap();
	scene.becomes("day.value", "Friday");
	assert_eq!(bot.choose(part(&look, "Day"), "Never"), Err(Refusal::Gone));

	assert_eq!(bot.press(part(&look, "Pagar 62 €")), Err(Refusal::Theirs));
	assert_eq!(bot.press(part(&look, "Go on")), Err(Refusal::Theirs));
	assert_eq!(
		bot.write(part(&look, "Letter"), "x", true),
		Err(Refusal::Theirs)
	);
	assert_eq!(
		bot.write(part(&look, "Card"), "1", false),
		Err(Refusal::Theirs)
	);
	assert_eq!(bot.press(part(&look, "Under")), Err(Refusal::Covered));
	assert_eq!(bot.press(999), Err(Refusal::Gone));
	assert_eq!(scene.run("window.paid"), Value::Null);
	// A page can send a form behind a button that says another thing.
	scene.run("letter.submit()");
	eventually("it is stopped", || {
		bot.look().ok().filter(|look| look.stopped)
	});
	assert_eq!(page.sight().address, "http://shop.test/");
	assert!(
		!web.asked
			.lock()
			.unwrap()
			.iter()
			.any(|asked| asked.starts_with("POST http://shop"))
	);

	// The person takes it: what they do is heard, and the bot is blind.
	page.input(Input::Text("nobody hears it".into()));
	page.give(Hands::Person);
	assert_eq!(bot.look(), Err(Refusal::Taken));
	assert_eq!(bot.press(part(&look, "From")), Err(Refusal::Taken));
	assert_eq!(bot.go("http://shop.test/next"), Err(Refusal::Taken));
	assert_eq!(page.sight().touched, None);
	scene.click("#pay");
	scene.becomes("window.paid", true);
	assert_eq!(scene.run("from.value"), "Roma");

	page.give(Hands::Bot);
	scene.run("setTimeout(() => confirm('Sure?'))");
	scene.asks();
	assert_eq!(bot.look(), Err(Refusal::Waits));
	page.answer(Answer::No);
	let look = bot.look().unwrap();
	bot.press(part(&look, "Go to the payment")).unwrap();
	eventually("the payment", || {
		let sight = page.sight();
		(sight.address == "http://shop.test/next" && !sight.loading).then_some(())
	});
	let look = bot.look().unwrap();
	assert_eq!(bot.press(part(&look, "Go")), Err(Refusal::Theirs));
}

#[test]
fn a_bot_sends_nothing_with_the_key_that_ends_what_it_writes() {
	let page = r#"<!doctype html><title>Chat</title><script>
		const sends = (event) => { if (event.key === 'Enter') window.sent = event.target.id }
		</script>
		<textarea id=long aria-label="Message to Ana" onkeydown="sends(event)"></textarea>
		<input id=short aria-label="Say something" onkeydown="sends(event)">
		<div id=rich contenteditable role=textbox aria-label="Note" onkeydown="sends(event)">-</div>
		<form id=form><textarea id=inside aria-label="Comment" onkeydown="sends(event)"></textarea></form>
		<input id=find aria-label="Search the chats" onkeydown="sends(event)">"#;
	let web = Web::with(&[("http://chat.test/", page)]);
	let Some(scene) = open_for(Hands::Bot, web.address) else {
		return;
	};
	scene.go("http://chat.test/");
	let bot = scene.page().reins();
	let look = bot.look().unwrap();
	for name in ["Message to Ana", "Say something", "Note", "Comment"] {
		let wrote = bot.write(part(&look, name), "hello", true);
		assert_eq!(wrote, Err(Refusal::Theirs), "{name}");
	}
	assert_eq!(scene.run("window.sent"), Value::Null);
	// The person sends it, and it can have it written for them.
	bot.write(part(&look, "Message to Ana"), "hello", false)
		.unwrap();
	scene.becomes("long.value", "hello");
	bot.write(part(&look, "Search the chats"), "Ana", true)
		.unwrap();
	scene.becomes("window.sent", "find");
}

#[test]
fn a_page_does_not_fill_the_disk_through_a_bot() {
	let page = r#"<title>Big</title><a href="/endless.bin" download="big.bin">Get</a>"#;
	let web = Web::with(&[("http://big.test/", page)]);
	let Some(scene) = open_for(Hands::Bot, web.address) else {
		return;
	};
	scene.go("http://big.test/");
	scene.run("document.querySelector('a').click()");
	let download = eventually("it is stopped", || {
		let sight = scene.page().sight();
		sight.downloads.into_iter().find(|file| file.failed)
	});
	assert_eq!((download.name.as_str(), download.file), ("big.bin", None));
}

#[test]
fn only_the_page_of_a_bot_changes_hands() {
	let Some(scene) = open(([127, 0, 0, 1], 9).into()) else {
		return;
	};
	scene.page().give(Hands::Bot);
	assert_eq!(scene.page().hands(), Hands::Person);
	assert_eq!(scene.page().reins().look(), Err(Refusal::Taken));
}
