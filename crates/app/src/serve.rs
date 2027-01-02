//! Astreo without a window: `astreo --serve`, for a computer that is always on or that has no screen.
//! Its devices work with it, and so does a window that is opened in it.

use std::{fs, io::ErrorKind, net::IpAddr, path::Path, process, sync::Arc, thread};

use astreo_engine::{
	Command, Computer, Engine, StoreError, Update, WITHOUT_WINDOW, default_database,
	link::{Connection, LinkCommand, Linking, Listen, Waiting, wait_to_be_stopped},
	sandbox::{Enclosure, Wall, WallError},
};
use async_channel::Receiver;

use crate::{
	single,
	text::{
		Language,
		devices::{self as words, Terminal},
	},
};

/// Where to listen, instead of in every private network of this computer.
const LISTEN: &str = "--listen";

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

/// Runs until somebody stops it, and says how it ended.
pub fn serve(listen: Listen) -> i32 {
	let said = words::terminal(Language::of_the_system());
	match run(listen, said) {
		Ok(()) => 0,
		Err(why) => {
			eprintln!("{why}");
			1
		}
	}
}

fn run(listen: Listen, said: &'static Terminal) -> Result<(), String> {
	let cannot = |error: StoreError| format!("{}: {error:?}", said.not_opened);
	let database = default_database().ok_or("HOME")?;
	let socket = single::windows(&database);
	let (engine, updates) = match Engine::open_at(&database, listen) {
		Ok(started) => started,
		// The one that runs gives another code.
		Err(StoreError::InUse) => {
			let (engine, updates) = Engine::beside(&socket).map_err(|_| said.has_window)?;
			return add_with(&engine, &updates, said);
		}
		Err(error) => return Err(cannot(error)),
	};
	crate::think(&engine, &database);
	engine
		.let_windows_in(&socket)
		.map_err(|error| cannot(error.into()))?;
	// What is kept was told before that was answered.
	let mut computer = Arc::<Computer>::default();
	while let Ok(update) = updates.try_recv() {
		if let Update::Computer(told) = update {
			computer = told;
		}
	}
	if computer.devices.is_empty() {
		println!();
		match database.parent().map(check_walls) {
			Some(Err(error)) => println!("  ! {} ({error:?})", said.no_walls),
			_ => println!("  ✓ {}", said.walls),
		}
		println!("  ✓ {}", said.main);
		println!("  ✓ {}", said.yours);
		add(&engine);
	} else {
		println!("{}", said.runs);
	}
	let telling = thread::spawn(move || {
		while let Ok(update) = updates.recv_blocking() {
			tell(update, &mut computer, said);
		}
	});
	let waited = wait_to_be_stopped();
	// It waits for what runs in the tasks to end, and for all to be saved.
	let closing = engine.close();
	drop(engine);
	telling.join().ok();
	drop(closing);
	waited.map_err(|error| error.to_string())
}

/// Whether the agents can be shut in here, which on Linux depends on what is installed.
fn check_walls(data: &Path) -> Result<(), WallError> {
	let folder = data.join(format!("walls-{}", process::id()));
	let (copy, private) = (folder.join("copy"), folder.join("private"));
	let checked = (|| {
		fs::create_dir_all(&copy)?;
		fs::create_dir_all(&private)?;
		Enclosure::raise(Wall::new(copy, private)).map(drop)
	})();
	match fs::remove_dir_all(&folder) {
		Err(error) if error.kind() != ErrorKind::NotFound => {
			eprintln!("astreo: {} stays: {error}", folder.display());
		}
		_ => {}
	}
	checked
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
		if tell(update, &mut computer, said) {
			return Ok(());
		}
	}
	Err(said.ended.into())
}

/// Says what there is to say of it. True when nobody else is coming with that code.
fn tell(update: Update, computer: &mut Arc<Computer>, said: &Terminal) -> bool {
	match update {
		Update::Computer(told) => *computer = told,
		Update::Linking(Some(linking)) => match &*linking {
			Linking::Opening => {}
			Linking::Waiting(waiting) => tell_ways(waiting, said),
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

fn tell_ways(waiting: &Waiting, said: &Terminal) {
	let Some(first) = waiting.ways.first() else {
		return;
	};
	println!("\n  {}\n\n    {}\n", said.paste, first.mac);
	println!("  {}\n", said.or_open);
	for way in &waiting.ways {
		println!("    {}", way.page);
	}
	println!("\n  {}\n", said.once);
}

#[cfg(test)]
mod tests {
	use super::*;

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
