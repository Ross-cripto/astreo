//! The whole way, with a real wall, a server behind it and a browser of this computer.

use std::{
	net::TcpStream,
	process::Command as Process,
	time::{Duration, Instant},
};

use async_channel::Receiver;

use super::*;
use crate::{Agent, Brought, Command, Engine, browser::Spot, engine::Message, needs};

const VIEW: Viewport = Viewport {
	width: 300,
	height: 200,
	phone: false,
	dark: false,
};

/// Listens where `PORT` says and answers a page. Without it, says that its port is not free.
const SERVER: &str = r#"use IO::Socket::INET; $| = 1;
if (!$ENV{PORT}) { print "Error: listen EADDRINUSE: address already in use\n"; exit 1 }
my $s = IO::Socket::INET->new(Listen => 9, LocalAddr => '127.0.0.1', LocalPort => $ENV{PORT}) or die $!;
print "\e[32mready\e[0m\n";
while (my $c = $s->accept) { while (my $l = <$c>) { last if $l eq "\r\n" }
print $c "HTTP/1.0 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Shop</title>hello"; close $c }"#;

struct Scene {
	engine: Engine,
	updates: Receiver<Update>,
	task: TaskId,
	folder: tempfile::TempDir,
}

impl Scene {
	fn new() -> Self {
		let folder = tempfile::tempdir().unwrap();
		let (project, data) = (folder.path().join("shop"), folder.path().join("data"));
		fs::create_dir_all(&project).unwrap();
		fs::create_dir(&data).unwrap();
		fs::write(project.join("server.pl"), SERVER).unwrap();
		for arguments in [
			&["init", "-q"][..],
			&["add", "."],
			&[
				"-c",
				"user.name=a",
				"-c",
				"user.email=a@b",
				"commit",
				"-qm",
				"one",
			],
		] {
			let mut git = Process::new("git");
			let done = git.args(arguments).current_dir(&project).status();
			assert!(done.unwrap().success());
		}
		let (engine, updates) = Engine::open(&data.join("astreo.db")).unwrap();
		engine.send(Command::AddProject {
			path: project.clone(),
		});
		let world = |wanted: &dyn Fn(&crate::World) -> bool| {
			loop {
				match updates.recv_blocking().unwrap() {
					Update::World(world) if wanted(&world) => return world,
					_ => {}
				}
			}
		};
		let project_id = world(&|world| !world.projects.is_empty()).projects[0].id;
		let make = move |state: &mut State| {
			state.make_task(project_id, "Cart".into(), Agent::Claude);
		};
		engine
			.inbox
			.try_send(Message::Apply(Box::new(make)))
			.unwrap();
		let task = world(&|world| world.tasks().next().is_some());
		let task = task.tasks().next().unwrap().id;
		Self {
			engine,
			updates,
			task,
			folder,
		}
	}

	fn start(&self, run: Option<&str>) {
		self.ask(WebCommand::Start {
			run: run.map(|run| Run::read(run).unwrap()),
			scale: 1.,
			view: VIEW,
		});
	}

	fn ask(&self, command: WebCommand) {
		self.engine.send(Command::Web(self.task, command));
	}

	fn run<T: Send + 'static>(&self, apply: impl FnOnce(&mut State) -> T + Send + 'static) -> T {
		let (tell, told) = mpsc::channel();
		let apply = move |state: &mut State| tell.send(apply(state)).unwrap();
		let message = Message::Apply(Box::new(apply));
		self.engine.inbox.try_send(message).unwrap();
		told.recv().unwrap()
	}

	/// The next web that is as it should.
	fn web(&self, wanted: impl Fn(&Web) -> bool) -> Arc<Web> {
		let until = Instant::now() + Duration::from_secs(60);
		let mut last = None;
		while Instant::now() < until {
			match self.updates.try_recv() {
				Ok(Update::Web(task, web)) if task == self.task => {
					if wanted(&web) {
						return web;
					}
					last = Some(web);
				}
				Ok(_) => {}
				Err(_) => thread::sleep(Duration::from_millis(10)),
			}
		}
		panic!("the last there was: {last:?}");
	}
}

fn failed(web: &Web) -> bool {
	matches!(web.stage, WebStage::Failed(_))
}

#[test]
fn the_web_of_a_task_goes_on_and_off() {
	if needs::browser().is_none() {
		return;
	}
	let scene = Scene::new();
	scene.start(None);
	let web = scene.web(failed);
	assert_eq!(web.stage, WebStage::Failed(WebTrouble::NothingToRun));

	scene.start(Some("perl server.pl"));
	let web = scene.web(|web| failed(web) || matches!(web.stage, WebStage::On(_)));
	let WebStage::On(served) = &web.stage else {
		panic!("it is not on: {web:?}");
	};
	let page = web.page.clone().unwrap();
	let until = Instant::now() + Duration::from_secs(20);
	while page.sight().address != format!("{}/", served.address) || page.sight().loading {
		assert!(Instant::now() < until, "{:?}", page.sight());
		thread::sleep(Duration::from_millis(10));
	}
	let outside = served.outside.as_deref().unwrap();
	let outside = outside.strip_prefix("http://").unwrap();
	assert!(TcpStream::connect(outside).is_ok());

	// What is said of the page goes with its picture, and so does the page when it is brought.
	let pointed = page.pick(Spot { x: 12., y: 15. }, &served.folder).unwrap();
	let (task, address) = (scene.task, served.address.clone());
	let handed = scene.run(move |state| {
		let said = about(&pointed, &address, "Say bye", &state.copies());
		let shown = Written::new([Part::Brought(Brought::Preview)]);
		[said, shown].map(|text| (state.source_of(task, &text), text))
	});
	let [said, shown] = handed.map(|(source, text)| source.hand(&text));
	assert!(
		said.text.starts_with("Say bye\n\nPointed at"),
		"{}",
		said.text
	);
	assert!(
		said.text.ends_with("\nPicture: pointed.png"),
		"{}",
		said.text
	);
	for handed in [said, shown] {
		let [picture] = &handed.files[..] else {
			panic!("{handed:?}");
		};
		assert!(fs::read(picture).unwrap().starts_with(b"\x89PNG"));
	}

	scene.ask(WebCommand::Stop);
	scene.web(|web| web.stage == WebStage::Off && web.page.is_none());
	let until = Instant::now() + Duration::from_secs(20);
	while TcpStream::connect(outside).is_ok() {
		assert!(Instant::now() < until, "the server is still there");
		thread::sleep(Duration::from_millis(50));
	}

	// It is remembered, and what it says when it fails is told.
	scene.ask(WebCommand::Look);
	let web = scene.web(|web| !web.runs.is_empty());
	assert_eq!(web.runs[0].to_string(), "perl server.pl");
	scene.start(Some(r#"perl -e 'print "one\ntwo\n"; exit 3'"#));
	let web = scene.web(failed);
	let said = vec!["one".to_owned(), "two".into()];
	assert_eq!(web.stage, WebStage::Failed(WebTrouble::Ended { said }));
	scene.start(Some("no-such-program-here"));
	let web = scene.web(failed);
	let name = "no-such-program-here".into();
	assert_eq!(web.stage, WebStage::Failed(WebTrouble::NoProgram(name)));

	// What never stops talking is shown a few times each second, and not line by line.
	scene.start(Some("perl -e '$| = 1; print qq(y\n) while 1'"));
	scene.web(|web| matches!(&web.stage, WebStage::Starting { said, .. } if said == "y"));
	thread::sleep(Duration::from_secs(1));
	let told = std::iter::from_fn(|| scene.updates.try_recv().ok()).count();
	assert!((1..20).contains(&told), "{told}");

	// Nothing of it is left when the engine closes, not even while it starts.
	scene.start(Some("perl server.pl"));
	scene.web(|web| matches!(web.stage, WebStage::Starting { .. }));
	let closing = scene.engine.close();
	while scene.updates.recv_blocking().is_ok() {}
	drop(closing);
	drop(scene.folder);
}

#[test]
fn the_web_is_the_one_that_a_terminal_has_on() {
	if needs::browser().is_none() {
		return;
	}
	let scene = Scene::new();
	let task = scene.task;
	let (give, wall) = mpsc::channel();
	scene.run(move |state| {
		state.with_wall(task, move |_, wall| give.send(wall.unwrap()).unwrap());
	});
	let wall = wall.recv_timeout(Duration::from_secs(60)).unwrap();
	// One that is kept for it. Where there are none, the task has all of them for itself.
	let port = wall.ports().first().copied().unwrap_or(4321);
	let line = ["env", &format!("PORT={port}"), "perl", "server.pl"];
	let line = line.map(Into::into).to_vec();
	scene.run(move |state| state.open_terminal(task, None, line));
	let until = Instant::now() + Duration::from_secs(20);
	while !wall.servers().contains(&port) {
		assert!(Instant::now() < until, "the terminal has nothing on");
		thread::sleep(Duration::from_millis(50));
	}
	drop(wall);

	scene.start(Some("perl server.pl"));
	let web = scene.web(|web| failed(web) || matches!(web.stage, WebStage::On(_)));
	let WebStage::On(served) = &web.stage else {
		panic!("it is not on: {web:?}");
	};
	assert_eq!(served.address, format!("http://localhost:{port}"));
	scene.ask(WebCommand::Stop);
	scene.web(|web| web.stage == WebStage::Off);
	let outside = served.outside.as_deref().unwrap();
	let outside = outside.strip_prefix("http://").unwrap();
	assert!(TcpStream::connect(outside).is_ok());

	// Closing the task ends it, and nothing waits for a wall that the web still has.
	scene.start(Some("perl server.pl"));
	scene.web(|web| matches!(web.stage, WebStage::On(_)));
	let closing = scene.engine.close();
	while scene.updates.recv_blocking().is_ok() {}
	drop(closing);
	assert!(TcpStream::connect(outside).is_err());
}
