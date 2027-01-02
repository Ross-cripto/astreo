//! What a device asked of the computer that has the projects and it isn't known to have.
//!
//! In the device it stays in a file that only the person reads, so that closing the window doesn't
//! lose it. In the computer what was already heard stays in the database, so that what comes once more
//! is not done once more, whichever of the two started again in between.

use std::{
	collections::{HashSet, VecDeque},
	fs, io,
	path::{Path, PathBuf},
	sync::Arc,
};

use serde::{Deserialize, Serialize};

use super::{
	identity::Print,
	talk::{new_run, read, write},
	wire::MOST,
};
use crate::{
	Command, Readers, StoreError, Update, engine::State, keys::KeyCommand, reach::Reach, replace,
};

const FILE: &str = "asked";
/// What goes with a command in what is sent.
const AROUND: usize = 1024;
/// Of how many windows the computer remembers what they asked.
const RUNS_KEPT: i64 = 500;

/// Something that was asked and won't be asked again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotArrived {
	/// A key with this name. Its value is nowhere but in the storage of the system.
	Key(String),
	/// What was brought from a file, which is still there.
	File,
	/// It can't be read what it was.
	Last,
	/// It is more than what goes in one piece to the other computer.
	TooBig,
}

pub(super) struct Asked {
	/// With the numbers, it says to the computer what it has already done.
	pub(super) run: u64,
	next: u64,
	waiting: VecDeque<(u64, Arc<Command>)>,
	/// Whose it is, and where it is kept.
	kept: Option<(Print, PathBuf)>,
}

#[derive(Serialize, Deserialize)]
struct File {
	to: Print,
	run: u64,
	next: u64,
	waiting: Vec<(u64, Kept)>,
}

#[derive(Serialize, Deserialize)]
enum Kept {
	Whole(Vec<u8>),
	Not(NotArrived),
}

impl Default for Asked {
	fn default() -> Self {
		Self {
			run: new_run(),
			next: 1,
			waiting: VecDeque::new(),
			kept: None,
		}
	}
}

impl Asked {
	/// What was asked of that computer before the window closed, and what of it is lost.
	pub(super) fn of(to: Print, folder: &Path) -> (Self, Vec<NotArrived>) {
		let file = folder.join(FILE);
		let (mut asked, mut lost) = (Self::default(), Vec::new());
		let found = match fs::read(&file) {
			Ok(bytes) => read::<File>(&bytes).map(Some),
			Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
			Err(error) => Err(error),
		};
		match found {
			// What was for another computer is of no use in this one.
			Ok(Some(before)) if before.to == to => {
				(asked.run, asked.next) = (before.run, before.next);
				for (number, kept) in before.waiting {
					match kept {
						Kept::Whole(bytes) => match read(&bytes) {
							Ok(command) => asked.waiting.push_back((number, Arc::new(command))),
							Err(_) => lost.push(NotArrived::Last),
						},
						Kept::Not(what) => lost.push(what),
					}
				}
			}
			Ok(_) => {}
			Err(_) => lost.push(NotArrived::Last),
		}
		asked.kept = Some((to, file));
		// What is lost is said once. If it stays there, it is said again.
		asked.keep().ok();
		(asked, lost)
	}

	pub(super) fn all(&self) -> impl Iterator<Item = &(u64, Arc<Command>)> {
		self.waiting.iter()
	}

	pub(super) fn is_empty(&self) -> bool {
		self.waiting.is_empty()
	}

	pub(super) fn next(&self) -> u64 {
		self.next
	}

	/// Those before it don't come again.
	pub(super) fn settled(&self) -> u64 {
		self.waiting.front().map_or(self.next, |(first, _)| *first)
	}

	/// Gives its number. It is not in the file until [`Self::keep`].
	pub(super) fn add(&mut self, command: Arc<Command>) -> Result<u64, NotArrived> {
		// What is brought was measured when it was read.
		let fits = is_brought(&command)
			|| write(&*command).is_ok_and(|bytes| bytes.len() <= MOST - AROUND);
		if !fits {
			return Err(NotArrived::TooBig);
		}
		// Each has all that is written.
		let is_older = |asked: &Command| match (asked, &*command) {
			(Command::SetDraft { project, .. }, Command::SetDraft { project: now, .. }) => {
				project == now
			}
			(Command::SetTaskDraft(task, draft), Command::SetTaskDraft(now, other)) => {
				task == now && draft.is_like(other)
			}
			_ => false,
		};
		self.waiting.retain(|(_, asked)| !is_older(asked));
		let number = self.next;
		self.next += 1;
		self.waiting.push_back((number, command));
		Ok(number)
	}

	pub(super) fn arrived(&mut self, number: u64) -> Option<Arc<Command>> {
		let at = self
			.waiting
			.iter()
			.position(|(asked, _)| *asked == number)?;
		let (_, command) = self.waiting.remove(at)?;
		// With others still there it can stay: it would be heard twice and done once.
		if self.waiting.is_empty() {
			self.keep().ok();
		}
		Some(command)
	}

	/// The computer is not the one of this device any more.
	pub(super) fn forget(&mut self) {
		self.waiting.clear();
		self.keep().ok();
		self.kept = None;
	}

	pub(super) fn keep(&self) -> io::Result<()> {
		let Some((to, file)) = &self.kept else {
			return Ok(());
		};
		if self.waiting.is_empty() {
			return match fs::remove_file(file) {
				Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
				_ => Ok(()),
			};
		}
		let waiting = self.waiting.iter();
		let waiting = waiting.map(|(number, command)| Ok((*number, kept(command)?)));
		let file_now = File {
			to: *to,
			run: self.run,
			next: self.next,
			waiting: waiting.collect::<io::Result<_>>()?,
		};
		replace(file, &write(&file_now)?, Readers::Private)
	}
}

/// It was read from a file, and it can be of any size.
fn is_brought(command: &Command) -> bool {
	matches!(
		command,
		Command::TakePhoto(_) | Command::Reach(Reach::Copy { .. })
	)
}

fn kept(command: &Command) -> io::Result<Kept> {
	Ok(match command {
		Command::Key(KeyCommand::Put { name, .. }) => Kept::Not(NotArrived::Key(name.clone())),
		// Which one it is has a number there, and its name is not known here.
		Command::Key(KeyCommand::Change { value: Some(_), .. }) => {
			Kept::Not(NotArrived::Key(String::new()))
		}
		brought if is_brought(brought) => Kept::Not(NotArrived::File),
		_ => Kept::Whole(write(command)?),
	})
}

/// Which of the things that a window asks it is. It comes again if the window doesn't know that it was
/// heard.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Once {
	pub run: u64,
	pub number: u64,
	/// Those before it don't come again.
	pub settled: u64,
}

impl State {
	pub(super) fn load_asked(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let read = || -> rusqlite::Result<Vec<(i64, String)>> {
			store.db().execute(
				"DELETE FROM asked WHERE id NOT IN (SELECT id FROM asked ORDER BY id DESC LIMIT ?1)",
				[RUNS_KEPT],
			)?;
			let mut rows = store.db().prepare("SELECT run, numbers FROM asked")?;
			let rows = rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
			rows.collect()
		};
		match read() {
			Ok(all) => {
				let all = all.into_iter().filter_map(|(run, numbers)| {
					Some((run.cast_unsigned(), serde_json::from_str(&numbers).ok()?))
				});
				self.links.asked = all.collect();
			}
			Err(error) => self.tell(Update::Failed(StoreError::from(error).into())),
		}
	}

	/// Whether it is the first time that it comes. It is written down before it is done: of the two,
	/// it is worse to say something twice to an agent.
	pub(crate) fn is_first(&mut self, once: Once) -> bool {
		let numbers: &mut HashSet<u64> = self.links.asked.entry(once.run).or_default();
		numbers.retain(|number| *number >= once.settled);
		let is_first = numbers.insert(once.number);
		if is_first && let Some(store) = &self.store {
			let numbers = serde_json::to_string(numbers).expect("they are numbers");
			let keep = "REPLACE INTO asked (run, numbers) VALUES (?1, ?2)";
			// The same disk says it when what is asked is saved.
			store
				.db()
				.execute(keep, (once.run.cast_signed(), numbers))
				.ok();
		}
		is_first
	}
}
