//! Astreo without a window: `astreo --serve`, for a computer that is always on or that has no screen.
//! Its devices work with it, and so does a window that is opened in it.

use std::{
	fs,
	net::IpAddr,
	os::unix::{fs::MetadataExt, process::CommandExt},
	path::{Path, PathBuf},
	process,
	sync::Arc,
	thread,
	time::{Duration, Instant},
};

use astreo_engine::{
	BY_ITSELF, Command, Computer, Engine, StoreError, Update, WITHOUT_WINDOW, default_database,
	link::{
		Connection, LinkCommand, Linking, Listen, Waiting, ask_in_terminal, wait_to_be_stopped,
	},
	sandbox::holds,
	set_up_service,
};
use async_channel::{Receiver, Sender};

use crate::{
	single,
	text::{
		Language,
		devices::{self as words, Terminal},
	},
	updates,
};

/// Writes the service that keeps it serving, and ends: for the install script.
pub const SET_UP: &str = "--set-up";
/// Gives a code of the one that is serving, if it has no device yet: for the install script.
pub const ADD: &str = "--add";
/// How long the one that was just started is waited for.
const STARTING: Duration = Duration::from_secs(20);
/// How often the one that runs by itself looks for what changed.
const LOOKS: Duration = Duration::from_secs(20);

/// Where to listen, instead of in every private network of this computer.
pub const LISTEN: &str = "--listen";

/// Whether Astreo was started to run without a window, and where the devices come in.
pub fn asked() -> Option<Listen> {
	asked_with(std::env::args().skip(1))
}

fn asked_with(given: impl Iterator<Item = String>) -> Option<Listen> {
	let given: Vec<String> = given.collect();
	let serves = given.iter().any(|argument| argument == WITHOUT_WINDOW);
	let addresses: Vec<IpAddr> = given
		.windows(2)
		.filter(|pair| pair[0] == LISTEN)
		.filter_map(|pair| pair[1].parse().ok())
		.collect();
	// An address that is not understood must not open the door in all of them.
	let limited = given.iter().any(|argument| argument == LISTEN);
	let listen = match limited {
		true => Listen::Only(addresses),
		false => Listen::Private,
	};
	serves.then_some(listen)
}

/// What this start is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
	/// A person started it, and reads what it says.
	Asked,
	/// The system started it.
	ByItself,
	SetUp,
	Add,
}

fn role(given: &[String]) -> Role {
	let has = |flag: &str| given.iter().any(|argument| argument == flag);
	match (has(SET_UP), has(ADD), has(BY_ITSELF)) {
		(true, _, _) => Role::SetUp,
		(_, true, _) => Role::Add,
		(_, _, true) => Role::ByItself,
		_ => Role::Asked,
	}
}

/// Runs until somebody stops it, and says how it ended.
pub fn serve(listen: Listen) -> i32 {
	let said = words::terminal(Language::of_the_system());
	let given: Vec<String> = std::env::args().skip(1).collect();
	let done = match role(&given) {
		Role::SetUp => set_up_service().map_err(|error| format!("{}: {error}", said.not_set_up)),
		Role::Add => add_to_the_one_that_starts(said),
		role => run(listen, role == Role::ByItself, said),
	};
	match done {
		Ok(()) => 0,
		Err(why) => {
			eprintln!("{why}");
			1
		}
	}
}

fn add_to_the_one_that_starts(said: &'static Terminal) -> Result<(), String> {
	let database = default_database().ok_or("HOME")?;
	let socket = single::windows(&database);
	let since = Instant::now();
	let (engine, updates) = loop {
		match Engine::beside(&socket) {
			Ok(started) => break started,
			Err(_) if since.elapsed() < STARTING => thread::sleep(Duration::from_millis(200)),
			// An Astreo with its window has the data, and lets nobody in this way.
			Err(_) if database.exists() && single::is_open(&database) => {
				return Err(said.has_window.into());
			}
			Err(_) => return Err(said.silent.into()),
		}
	};
	// What is kept comes first, and says whether there is a device.
	while let Ok(update) = updates.recv_blocking() {
		if let Update::Computer(computer) = update {
			if !computer.devices.is_empty() {
				println!("{}", said.runs);
				return Ok(());
			}
			say_what_holds(&database, said);
			return add_with(&engine, &updates, said);
		}
	}
	Err(said.ended.into())
}

/// The ticks: each one is tried now.
fn say_what_holds(database: &Path, said: &Terminal) {
	println!();
	match database.parent().map(holds) {
		Some(Ok(held)) => {
			println!("  ✓ {}", said.walls);
			if held.writes {
				println!("  ✓ {}", said.main);
			}
			if held.reads {
				println!("  ✓ {}", said.keys);
			}
		}
		Some(Err(error)) => println!("  ! {} ({error:?})", said.no_walls),
		None => println!("  ! {}", said.no_walls),
	}
}

fn run(listen: Listen, by_itself: bool, said: &'static Terminal) -> Result<(), String> {
	let cannot = |error: StoreError| format!("{}: {error:?}", said.not_opened);
	let database = default_database().ok_or("HOME")?;
	let socket = single::windows(&database);
	let (engine, updates) = loop {
		match Engine::open_at(&database, listen.clone()) {
			Ok(started) => break started,
			// A window has it: this one takes over when it is closed.
			Err(StoreError::InUse) if by_itself => thread::sleep(LOOKS),
			// The one that runs gives another code.
			Err(StoreError::InUse) => {
				let (engine, updates) = Engine::beside(&socket).map_err(|_| said.has_window)?;
				return add_with(&engine, &updates, said);
			}
			Err(error) => return Err(cannot(error)),
		}
	};
	crate::think(&engine, &database);
	engine
		.let_windows_in(&socket)
		.map_err(|error| cannot(error.into()))?;
	let program = std::env::current_exe().ok();
	if let Some(releases) = program.as_deref().and_then(updates::releases_of) {
		engine.send(Command::WatchReleases(releases));
	}
	// What is kept was told before that was answered.
	let mut computer = Arc::<Computer>::default();
	while let Ok(update) = updates.try_recv() {
		if let Update::Computer(told) = update {
			computer = told;
		}
	}
	// Nobody reads what the system starts, and a code must not stay in its journal.
	if by_itself {
	} else if computer.devices.is_empty() {
		say_what_holds(&database, said);
		add(&engine);
	} else {
		println!("{}", said.runs);
	}
	let (over, is_over) = async_channel::bounded(1);
	let ended = over.clone();
	let asking = engine.clone();
	let telling = thread::spawn(move || {
		while let Ok(update) = updates.recv_blocking() {
			if !by_itself {
				tell(&asking, update, &mut computer, said);
			}
		}
		// If nobody had asked for it, it has failed, and there is nothing to wait for.
		ended.try_send(()).ok();
	});
	// Kept while it waits, so the channel does not close under who waits.
	let _never = over.clone();
	let newer = program
		.filter(|_| by_itself)
		.map(|program| watch_program(engine.clone(), program, over));
	let waited = wait_to_be_stopped(is_over);
	let has_failed = engine.has_ended();
	// It waits for what runs in the tasks to end, and for all to be saved.
	let closing = engine.close();
	drop(engine);
	telling.join().ok();
	drop(closing);
	waited.map_err(|error| error.to_string())?;
	if has_failed {
		// With an error, so that the system starts it again.
		return Err(said.failed.into());
	}
	match newer.and_then(|newer| newer.try_recv().ok()) {
		// In the same process, so whoever keeps it running sees no end.
		Some(program) => Err(process::Command::new(program)
			.args(std::env::args_os().skip(1))
			.exec()
			.to_string()),
		None => Ok(()),
	}
}

/// What tells one file from another that took its place.
fn stamp(program: &Path) -> Option<(u64, u64, i64, u64)> {
	let file = fs::metadata(program).ok()?;
	Some((file.dev(), file.ino(), file.mtime(), file.len()))
}

/// Says to `due` when another program took the place of this one, by its own update or by the
/// install script, and nothing is at work. What it returns then has which program to start.
fn watch_program(engine: Engine, program: PathBuf, due: Sender<()>) -> Receiver<PathBuf> {
	let (which, is_which) = async_channel::bounded(1);
	let was = stamp(&program);
	thread::spawn(move || {
		loop {
			thread::sleep(LOOKS);
			if is_due(&program, was, || engine.is_idle()) {
				which.try_send(program).ok();
				due.try_send(()).ok();
				return;
			}
		}
	});
	is_which
}

/// A program that is gone is not a newer one.
fn is_due(program: &Path, was: Option<(u64, u64, i64, u64)>, idle: impl FnOnce() -> bool) -> bool {
	let now = stamp(program);
	now.is_some() && now != was && idle()
}

fn add(engine: &Engine) {
	let words = words::words(Language::of_the_system());
	engine.send(Command::Link(LinkCommand::Add(words)));
}

/// Gives a code of the one that runs, and waits for the device.
fn add_with(
	engine: &Engine,
	updates: &Receiver<Update>,
	said: &'static Terminal,
) -> Result<(), String> {
	add(engine);
	let mut computer = Arc::default();
	let mut is_there = false;
	while let Ok(update) = updates.recv_blocking() {
		if let Update::There(there) = &update {
			let was_there = is_there;
			is_there = there.connection == Connection::On;
			// It was closed, and its code with it.
			if was_there && !is_there {
				break;
			}
		}
		if tell(engine, update, &mut computer, said) {
			return Ok(());
		}
	}
	Err(said.ended.into())
}

/// Says what there is to say of it. True when nobody else is coming with that code.
fn tell(
	engine: &Engine,
	update: Update,
	computer: &mut Arc<Computer>,
	said: &'static Terminal,
) -> bool {
	match update {
		Update::Computer(told) => *computer = told,
		// The person said no, or another window adds a device now.
		Update::Linking(None) => {
			println!("  {}", said.late);
			return true;
		}
		Update::Linking(Some(linking)) => match &*linking {
			Linking::Opening => {}
			Linking::Waiting(waiting) => tell_ways(waiting, said),
			Linking::Asks { name } => ask(engine.clone(), name, said),
			Linking::Joined(id) => {
				let joined = computer.devices.iter().find(|device| device.id == *id);
				if let Some(device) = joined {
					println!("  ✓ {}: {}", said.joined, device.name);
				}
				return true;
			}
			Linking::Ended(_) => {
				println!("  {}", said.late);
				return true;
			}
			Linking::NoNetwork => {
				println!("  ! {}", said.no_network);
				return true;
			}
			Linking::Failed { detail } => {
				println!("  ! {}: {detail}", said.not_open);
				return true;
			}
		},
		Update::Failed(failure) => eprintln!("astreo: {failure:?}"),
		_ => {}
	}
	false
}

/// Whether who came with the code is the person's. It waits apart: who came may go away.
fn ask(engine: Engine, name: &str, said: &'static Terminal) {
	let question = format!("  {name} {} {} ", said.wants_in, said.yes_or_no);
	thread::spawn(move || {
		let answer = ask_in_terminal(&question);
		if answer.is_err() {
			println!("{question}\n  ! {}", said.nobody);
		}
		let is_yes = answer.is_ok_and(|it| said.yes.contains(&&*it.trim().to_lowercase()));
		engine.send(Command::Link(match is_yes {
			true => LinkCommand::LetIn,
			false => LinkCommand::Stop,
		}));
	});
}

fn tell_ways(waiting: &Waiting, said: &Terminal) {
	let Some(first) = waiting.ways.first() else {
		return;
	};
	println!("  ✓ {}", said.yours);
	println!("\n  {}\n", said.open_it);
	for way in &waiting.ways {
		println!("    {}", way.page);
	}
	// Apart: in the address, a browser would send it where everybody in the network hears it.
	println!("\n  {} {}\n\n  {}", said.code, waiting.code, said.once);
	println!("\n  {}\n\n    {}\n", said.or_paste, first.mac);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_one_that_runs_by_itself_changes_only_to_another_program_and_when_idle() {
		let folder = tempfile::tempdir().unwrap();
		let program = folder.path().join("astreo");
		fs::write(&program, "old").unwrap();
		let was = stamp(&program);
		assert!(!is_due(&program, was, || true));
		let next = folder.path().join("next");
		fs::write(&next, "newer").unwrap();
		fs::rename(&next, &program).unwrap();
		assert!(!is_due(&program, was, || false));
		assert!(is_due(&program, was, || true));
		fs::remove_file(&program).unwrap();
		assert!(!is_due(&program, was, || true));
	}

	#[test]
	fn the_install_script_starts_it_for_what_it_asks() {
		let script = include_str!("../../../packaging/install.sh");
		for (flag, expected) in [(SET_UP, Role::SetUp), (ADD, Role::Add)] {
			assert!(script.contains(&format!("{WITHOUT_WINDOW} {flag}")));
			assert_eq!(role(&[WITHOUT_WINDOW.into(), flag.into()]), expected);
		}
		assert_eq!(role(&[BY_ITSELF.into()]), Role::ByItself);
	}

	#[test]
	fn it_only_listens_where_it_is_told() {
		let asked = |given: &[&str]| asked_with(given.iter().map(|it| (*it).to_owned()));
		assert_eq!(asked(&["--sample"]), None);
		assert_eq!(asked(&["--serve"]), Some(Listen::Private));
		let here = "127.0.0.1".parse().unwrap();
		assert_eq!(
			asked(&["--serve", "--listen", "127.0.0.1"]),
			Some(Listen::Only(vec![here]))
		);
		for wrong in [
			&["--serve", "--listen"][..],
			&["--serve", "--listen", "home"],
		] {
			assert_eq!(asked(wrong), Some(Listen::Only(Vec::new())));
		}
	}
}
