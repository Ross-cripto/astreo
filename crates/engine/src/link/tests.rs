use std::{
	io,
	net::{IpAddr, Ipv4Addr, SocketAddr},
	sync::{
		Arc, Mutex,
		mpsc::{self, Receiver},
	},
	time::Duration,
};

use tokio::{
	io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
	net::{TcpListener, TcpStream},
};

use super::{
	addresses::Listen,
	call::{self, Home, Missing, PairFailure},
	door::{CodeEnd, Door, Event, Newcomer, Paired},
	identity::Identity,
	page::Words,
	pair::{Code, Invitation},
	tls,
};

const SOON: Duration = Duration::from_secs(10);

/// A computer with its door open only for this same computer.
struct Computer {
	me: Arc<Identity>,
	door: Door,
	at: SocketAddr,
	events: Receiver<Event>,
}

impl Computer {
	fn new(devices: Vec<Paired>) -> Self {
		let (tell, events) = mpsc::channel();
		let me = Identity::new();
		let here = Listen::Only(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
		let tell = Mutex::new(tell);
		let tell = move |event| drop(tell.lock().unwrap().send(event));
		let door = Door::open(me.clone(), "home".into(), here, Some(0), devices, tell).unwrap();
		let Event::At(at) = events.recv_timeout(SOON).unwrap() else {
			panic!("it says where it is first");
		};
		Self {
			me,
			door,
			at: at[0],
			events,
		}
	}

	fn invite(&self) -> Invitation {
		self.door.wait_for_device(Arc::new(Words::default()));
		self.door.invitation(self.at).unwrap()
	}

	/// Who came with the code, while something else goes on.
	async fn newcomer(&self) -> Newcomer {
		loop {
			match self.events.try_recv() {
				Ok(Event::Comes(newcomer)) => return newcomer,
				Ok(other) => panic!("{other:?}"),
				Err(_) => tokio::time::sleep(Duration::from_millis(2)).await,
			}
		}
	}

	fn event(&self) -> Event {
		self.events.recv_timeout(SOON).unwrap()
	}
}

/// Any other code.
fn another(code: Code) -> Code {
	loop {
		let other = Code::new();
		if other != code {
			return other;
		}
	}
}

fn run<T>(what: impl Future<Output = T>) -> T {
	tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.unwrap()
		.block_on(async { tokio::time::timeout(SOON * 2, what).await.unwrap() })
}

/// All that comes until the other hangs up, which it has to do.
async fn all(stream: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
	let mut said = Vec::new();
	match stream.read_to_end(&mut said).await {
		Ok(_) => {}
		Err(error) => assert_eq!(error.kind(), io::ErrorKind::ConnectionReset),
	}
	said
}

async fn say(at: SocketAddr, what: &[u8]) -> Vec<u8> {
	let mut stream = TcpStream::connect(at).await.unwrap();
	stream.write_all(what).await.unwrap();
	all(&mut stream).await
}

fn paired(computer: &Computer, device: &Identity) -> Home {
	let invitation = computer.invite();
	let add = async {
		let newcomer = computer.newcomer().await;
		assert_eq!(newcomer.paired.print, device.print());
		assert_eq!((&*newcomer.name, newcomer.is_sure), ("laptop", true));
		assert!(computer.door.add(newcomer));
	};
	let pairing = call::pair(device, "laptop", &invitation);
	run(async { tokio::join!(pairing, add).0 }).unwrap()
}

/// What a person has after reading it.
fn typed(invitation: Invitation) -> Invitation {
	Invitation {
		copied: None,
		..invitation
	}
}

#[test]
fn a_device_comes_with_the_code_and_then_by_itself() {
	let computer = Computer::new(Vec::new());
	let device = Identity::new();
	let home = paired(&computer, &device);
	assert_eq!(home.name, "home");
	let (mut stream, at) = run(call::reach(&device, &home)).unwrap();
	assert_eq!(at, computer.at);
	let Event::In(who, _, out) = computer.event() else {
		panic!("the device came in");
	};
	assert_eq!(who, device.print());

	// Taken out, its connection ends and its key is worth nothing.
	assert!(!*out.borrow());
	computer.door.forget(device.print());
	assert!(*out.borrow());
	assert_eq!(
		run(call::reach(&device, &home)).unwrap_err(),
		Missing::HungUp
	);
	drop(out);
	run(async { stream.shutdown().await.ok() });
}

#[test]
fn who_has_the_code_is_nobody_until_the_person_says_so() {
	let computer = Computer::new(Vec::new());
	let device = Identity::new();
	let invitation = typed(computer.invite());
	let pairing = || call::pair(&device, "laptop", &invitation);
	// The connection is made when it is theirs, and a no is heard by who waits.
	let met = run(async {
		let no = async {
			let newcomer = computer.newcomer().await;
			assert!(!newcomer.is_sure);
			let known = [(newcomer.paired.print, newcomer.paired.knock)];
			assert_eq!(known[0].0, device.print());
			assert_eq!(
				say(computer.at, &super::door::knock(&known[0].1)).await,
				b""
			);
		};
		tokio::join!(pairing(), no).0
	});
	assert_eq!(met, Err(PairFailure::NotLetIn));

	// What was copied here and is of another code doesn't make it sure.
	let old = computer.invite();
	let now = Invitation {
		copied: old.copied,
		..computer.invite()
	};
	let wait = async { computer.newcomer().await.is_sure };
	let pairing = call::pair(&device, "laptop", &now);
	assert!(!run(async { tokio::join!(pairing, wait).1 }));

	// It goes away before the yes.
	let now = typed(computer.invite());
	run(async {
		let newcomer = tokio::select! {
			newcomer = computer.newcomer() => newcomer,
			_ = call::pair(&device, "laptop", &now) => panic!("nobody said yes"),
		};
		while computer.events.try_recv().is_err() {
			tokio::time::sleep(Duration::from_millis(2)).await;
		}
		assert!(!computer.door.add(newcomer));
	});
}

#[test]
fn who_says_nothing_does_not_keep_a_device_out() {
	let computer = Computer::new(Vec::new());
	let device = Identity::new();
	let home = paired(&computer, &device);
	run(async {
		let mut silent = Vec::new();
		for _ in 0..80 {
			silent.push(TcpStream::connect(computer.at).await.unwrap());
		}
		call::reach(&device, &home).await.unwrap();
	});
}

#[test]
fn a_code_works_once() {
	let computer = Computer::new(Vec::new());
	let invitation = computer.invite();
	run(async {
		let add = async { computer.door.add(computer.newcomer().await) };
		let one = Identity::new();
		tokio::join!(call::pair(&one, "one", &invitation), add).0
	})
	.unwrap();
	let again = run(call::pair(&Identity::new(), "two", &invitation));
	assert_eq!(again, Err(PairFailure::NotWaiting));
}

#[test]
fn who_tries_codes_runs_out_of_them() {
	let computer = Computer::new(Vec::new());
	let invitation = computer.invite();
	let wrong = Invitation {
		code: another(invitation.code),
		..invitation
	};
	for _ in 0..5 {
		let tried = run(call::pair(&Identity::new(), "guess", &wrong));
		assert_eq!(tried, Err(PairFailure::NotTheCode));
	}
	assert!(matches!(computer.event(), Event::CodeEnded(CodeEnd::Tried)));
	// Not even the right one works now.
	let late = run(call::pair(&Identity::new(), "person", &invitation));
	assert_eq!(late, Err(PairFailure::NotWaiting));
}

#[test]
fn many_at_once_have_no_more_tries_than_one() {
	let computer = Computer::new(Vec::new());
	let invitation = computer.invite();
	let wrong = Invitation {
		code: another(invitation.code),
		..invitation
	};
	let tried = run(async {
		let mut all = tokio::task::JoinSet::new();
		for _ in 0..20 {
			all.spawn(async move { call::pair(&Identity::new(), "guess", &wrong).await });
		}
		all.join_all().await
	});
	let heard = |what| tried.iter().filter(|it| **it == Err(what)).count();
	assert!(heard(PairFailure::NotTheCode) <= 5);
	assert_eq!(
		heard(PairFailure::NotTheCode) + heard(PairFailure::NotWaiting),
		20
	);
}

#[test]
fn the_command_only_goes_to_the_computer_it_was_copied_from() {
	let (computer, impostor) = (Computer::new(Vec::new()), Computer::new(Vec::new()));
	// It even has the code, and it is where the other should be.
	let theirs = impostor.invite();
	let (_, pass) = theirs.copied.unwrap();
	let copied = Invitation {
		copied: Some((computer.me.print(), pass)),
		..theirs
	};
	let met = run(call::pair(&Identity::new(), "laptop", &copied));
	assert_eq!(met, Err(PairFailure::NotWaiting));
}

/// With the code typed by hand nothing says whose key it has to be. Who is in the middle has a
/// connection with each one and passes on what they say.
#[test]
fn who_is_in_the_middle_does_not_get_in_by_passing_on_what_is_said() {
	let computer = Computer::new(Vec::new());
	let invitation = computer.invite();
	let met = run(async {
		let middle = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
		let at = middle.local_addr().unwrap();
		let between = async {
			let me = Identity::new();
			let (stream, _) = middle.accept().await.unwrap();
			let accepting = tokio_rustls::TlsAcceptor::from(tls::to_computer(&me, None));
			let mut device = accepting.accept(stream).await.unwrap();
			let stream = TcpStream::connect(computer.at).await.unwrap();
			let name =
				tokio_rustls::rustls::pki_types::ServerName::IpAddress(computer.at.ip().into());
			let mut real = tokio_rustls::TlsConnector::from(tls::to_go(&me, None, tls::PAIR))
				.connect(name, stream)
				.await
				.unwrap();
			tokio::io::copy_bidirectional(&mut device, &mut real)
				.await
				.ok();
		};
		let typed = Invitation {
			address: at,
			..typed(invitation)
		};
		let device = Identity::new();
		let pairing = call::pair(&device, "laptop", &typed);
		tokio::join!(pairing, between).0
	});
	assert_eq!(met, Err(PairFailure::NotTheCode));
	// Nobody was added.
	assert!(computer.events.try_recv().is_err());
}

#[test]
fn a_stranger_hears_nothing() {
	let device = Identity::new();
	let known = Paired {
		print: device.print(),
		knock: [3; 32],
	};
	let computer = Computer::new(vec![known]);
	let mut hello = vec![0x16, 3, 1, 0, 4];
	hello.extend([1, 0, 0, 0]);
	let mut wrong = super::door::knock(&[4; 32]).to_vec();
	wrong.extend(&hello);
	run(async {
		for said in [
			&b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"[..],
			b"SSH-2.0-x\r\n",
			&hello,
			&wrong,
		] {
			assert_eq!(say(computer.at, said).await, b"", "{said:?}");
		}
	});
	// Not even with the key of a device, if it is not what the computer remembers of it.
	let invitation = Invitation {
		address: computer.at,
		code: Code::new(),
		copied: None,
	};
	let met = run(call::pair(&device, "laptop", &invitation));
	assert_eq!(met, Err(PairFailure::NotWaiting));
}

#[test]
fn a_knock_that_was_seen_is_of_no_use() {
	let device = Identity::new();
	let known = Paired {
		print: device.print(),
		knock: [3; 32],
	};
	let computer = Computer::new(vec![known]);
	let seen = super::door::knock(&[3; 32]);
	run(async {
		// The first time there is somebody, who waits for TLS.
		let mut first = TcpStream::connect(computer.at).await.unwrap();
		first.write_all(&seen).await.unwrap();
		let waits = tokio::time::timeout(Duration::from_millis(200), first.read_u8()).await;
		assert!(waits.is_err());
		assert_eq!(say(computer.at, &seen).await, b"");
	});
}

#[test]
fn who_has_the_knock_and_not_the_key_does_not_come_in() {
	let computer = Computer::new(Vec::new());
	let device = Identity::new();
	let home = paired(&computer, &device);
	let thief = Identity::new();
	run(async {
		// In TLS 1.3 who calls is refused after it thinks that it is in.
		if let Ok((mut stream, _)) = call::reach(&thief, &home).await {
			let mut said = Vec::new();
			assert!(stream.read_to_end(&mut said).await.is_err());
			assert_eq!(said, b"");
		}
	});
	assert!(computer.events.try_recv().is_err());
}

#[test]
fn what_is_served_is_there_only_while_a_device_is_added() {
	let computer = Computer::new(Vec::new());
	let page = || run(say(computer.at, b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"));
	assert_eq!(page(), b"");
	let code = computer.invite().code.to_string();
	let said = String::from_utf8(page()).unwrap();
	assert!(said.starts_with("HTTP/1.1 200"), "{said}");
	// It is in clear: who listens doesn't learn the code, nor does a page ask for it.
	assert!(!said.contains(&code) && !said.contains("location"));
	// The script is only for who checks the key, and this is not the way.
	let script = run(say(computer.at, b"GET /mac HTTP/1.1\r\nHost: x\r\n\r\n"));
	assert!(script.starts_with(b"HTTP/1.1 404"));
	computer.door.stop_waiting();
	assert_eq!(page(), b"");
}

/// The command as it is pasted, with the `curl` of this computer.
#[test]
fn the_command_runs_only_what_comes_from_the_right_computer() {
	let (computer, impostor) = (Computer::new(Vec::new()), Computer::new(Vec::new()));
	let words = Arc::new(Words {
		missing: "not here".into(),
		..Words::default()
	});
	computer.door.wait_for_device(words.clone());
	impostor.door.wait_for_device(words);
	let paste = |at| {
		let invitation = computer.door.invitation(at).unwrap();
		let command = Door::to_paste("mac", &invitation).unwrap();
		// Nothing is opened: who runs the tests may have Astreo.
		let command = command.replace("| sh", "| PATH=/nowhere /bin/sh");
		let done = std::process::Command::new("/bin/sh")
			.args(["-c", &command])
			.output()
			.unwrap();
		String::from_utf8([done.stdout, done.stderr].concat()).unwrap()
	};
	let said = paste(computer.at);
	assert!(said.contains("not here"), "{said}");
	let said = paste(impostor.at);
	assert!(
		!said.contains("not here") && said.contains("curl"),
		"{said}"
	);
}
