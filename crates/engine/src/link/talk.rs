//! What a device and the computer it works with say to each other.
//!
//! What the window asks and what the engine tells goes as it is, in a compact form of it. What is
//! alive, a terminal or a page, goes by its number: the computer sends how it looks and the device
//! what is done to it.

use std::{io, net::SocketAddr, path::PathBuf, sync::Arc};

use rmp_serde::config::BytesMode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{folders::Folders, screens::ScreenChange};
use crate::{
	BotId, Command, Conversation, Halt, ProjectId, TaskId, Update,
	bots::{self, Said},
	browser::{Act as PageAct, Hands, Page, Pointed, Sight, Spot},
	conversation::{Context, Entry, Ready},
	terminal::{Act as TerminalAct, Session, SessionId, Stage},
	web::{Run, Web, WebStage},
};

/// Goes up with any change in what is said here, in [`Command`] or in [`Update`]: two computers with
/// different ones don't understand each other, and one of them has to be updated. The test in
/// `travels.rs` fails until it is looked at.
pub(super) const PROTOCOL: u32 = 1;

/// The first thing each says, in a form that never changes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Hello {
	pub protocol: u32,
	/// Different each time that Astreo starts.
	pub run: u64,
	/// Where the computer that has the projects can be found now.
	#[serde(default)]
	pub addresses: Vec<SocketAddr>,
}

impl Hello {
	pub(super) fn of(run: u64, addresses: Vec<SocketAddr>) -> Self {
		Self {
			protocol: PROTOCOL,
			run,
			addresses,
		}
	}
}

pub(super) fn new_run() -> u64 {
	getrandom::u64().expect("the system gives random numbers")
}

/// What a device says.
#[derive(Serialize, Deserialize)]
pub(super) enum Ask {
	/// It is said again after losing the connection, until the computer has it: it has to do once what
	/// comes twice with the same number. Those below `settled` don't come again.
	Do {
		number: u64,
		settled: u64,
		command: Arc<Command>,
	},
	/// What the window looks at, and what is of no use later. If it is lost it isn't said again.
	Look(Arc<Command>),
	Terminal(u64, TerminalAct),
	Page(u64, PageAct),
	/// The files that a page asked for, with their names.
	Files(u64, Vec<(String, Vec<u8>)>),
	/// What is answered with the same number.
	Want(u64, Want),
	/// It has come, and the next one can.
	Seen(Live),
}

#[derive(Serialize, Deserialize)]
pub(super) enum Want {
	SelectedText(u64),
	Pick(u64, Spot),
	/// A part of it, from that byte on. At the end there is nothing in it.
	Download(u64, String, u64),
	/// A picture of the person's or of a bot, which the engine told of by its path.
	Picture(PathBuf),
	/// The folders inside one, or inside the home of the person.
	Folders(Option<PathBuf>),
}

/// What changes all the time, of which only so much is sent ahead of who looks at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum Live {
	Screen(u64),
	Picture(u64),
}

/// What the computer says.
#[derive(Serialize, Deserialize)]
pub(super) enum Tell {
	/// It has the command of that number.
	Done(u64),
	News(News),
	Screen(u64, ScreenChange),
	Sight(u64, Box<Sight>, Hands),
	/// The person copied it in a page from this device.
	Copied(u64, String),
	/// As it left the browser.
	Picture(u64, Vec<u8>),
	Got(u64, Option<Got>),
	/// The person took this device out.
	TakenOut,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Got {
	Text(String),
	Pointed(Box<Pointed>),
	File(Vec<u8>),
	Folders(Folders),
}

/// What the engine tells, as it travels.
#[derive(Serialize, Deserialize)]
pub(super) enum News {
	Plain(Update),
	Conversation(Talking, ConversationThere),
	Talk(BotId, Grown<Said>),
	/// With its browser, which is not in what is kept of a bot.
	Bot(BotId, Arc<bots::Inside>, Option<BrowserThere>),
	Web(TaskId, WebThere),
	Terminals(TaskId, Vec<SessionThere>),
}

/// Each conversation with an agent that there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum Talking {
	Task(TaskId),
	Harness(ProjectId),
}

/// What is said grows by its end: what there was is not sent again.
#[derive(Serialize, Deserialize)]
#[serde(bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>"))]
pub(super) struct Grown<T> {
	/// How many of the ones that were sent before stay as they were.
	same: usize,
	then: Vec<Arc<T>>,
}

impl<T: PartialEq> Grown<T> {
	pub(super) fn since(before: &[Arc<T>], now: &[Arc<T>]) -> Self {
		let pairs = before.iter().zip(now);
		let same = pairs.take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
		Self {
			same,
			then: now[same..].to_vec(),
		}
	}

	/// What did not change is the same as in the ones of before, which the window looks at.
	pub(super) fn after(self, before: &[Arc<T>]) -> io::Result<Vec<Arc<T>>> {
		let same = before.get(..self.same).ok_or(io::ErrorKind::InvalidData)?;
		let mut all = same.to_vec();
		for (at, new) in (self.same..).zip(self.then) {
			all.push(match before.get(at) {
				Some(old) if **old == *new => old.clone(),
				_ => new,
			});
		}
		Ok(all)
	}
}

#[derive(Serialize, Deserialize)]
pub(super) struct ConversationThere {
	entries: Grown<Entry>,
	model: String,
	context: Context,
	ready: Option<Ready>,
}

impl ConversationThere {
	pub(super) fn since(before: Option<&Conversation>, now: &Conversation) -> Self {
		let before = before.map_or(&[][..], |before| &before.entries);
		Self {
			entries: Grown::since(before, &now.entries),
			model: now.model.clone(),
			context: now.context,
			ready: now.ready,
		}
	}

	pub(super) fn after(self, before: Option<&Conversation>) -> io::Result<Conversation> {
		let before = before.map_or(&[][..], |before| &before.entries);
		Ok(Conversation {
			entries: self.entries.after(before)?,
			model: self.model,
			context: self.context,
			ready: self.ready,
		})
	}
}

/// Whose a page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
	Task(TaskId),
	Bot(BotId),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct PageThere {
	pub id: u64,
	/// How many pixels of the screen there are in one of it.
	pub scale: f32,
}

impl PageThere {
	fn of(page: &Page) -> Self {
		Self {
			id: page.id(),
			scale: page.scale(),
		}
	}
}

#[derive(Serialize, Deserialize)]
pub(super) struct BrowserThere {
	pub page: PageThere,
	pub control: bots::Control,
}

impl BrowserThere {
	pub(super) fn of(browser: &bots::Browser) -> Self {
		Self {
			page: PageThere::of(&browser.page),
			control: browser.control,
		}
	}
}

#[derive(Serialize, Deserialize)]
pub(super) struct WebThere {
	pub runs: Vec<Run>,
	pub stage: WebStage,
	pub page: Option<PageThere>,
}

impl WebThere {
	pub(super) fn of(web: &Web) -> Self {
		let mut stage = web.stage.clone();
		if let WebStage::On(served) = &mut stage {
			// It is an address of that computer, where no browser of this one gets.
			served.outside = None;
		}
		Self {
			runs: web.runs.clone(),
			stage,
			page: web.page.as_deref().map(PageThere::of),
		}
	}
}

#[derive(Serialize, Deserialize)]
pub(super) struct SessionThere {
	pub id: SessionId,
	pub name: Option<Arc<str>>,
	pub number: usize,
	pub stage: StageThere,
}

#[derive(Serialize, Deserialize)]
pub(super) enum StageThere {
	Opening,
	Open(u64),
	Failed(Halt),
}

impl SessionThere {
	pub(super) fn of(session: &Session) -> Self {
		Self {
			id: session.id,
			name: session.name.clone(),
			number: session.number,
			stage: match &session.stage {
				Stage::Opening => StageThere::Opening,
				Stage::Open(opened) => StageThere::Open(opened.terminal.id()),
				Stage::Failed(halt) => StageThere::Failed(halt.clone()),
			},
		}
	}
}

/// With the names of the fields, because some types leave out the empty ones.
pub(super) fn write(what: &impl Serialize) -> io::Result<Vec<u8>> {
	let mut bytes = Vec::new();
	let mut to = rmp_serde::Serializer::new(&mut bytes)
		.with_struct_map()
		.with_bytes(BytesMode::ForceAll);
	what.serialize(&mut to).map_err(io::Error::other)?;
	Ok(bytes)
}

/// Without them, for what is sent many times in a second.
pub(super) fn write_short(what: &impl Serialize) -> io::Result<Vec<u8>> {
	let mut bytes = Vec::new();
	let mut to = rmp_serde::Serializer::new(&mut bytes).with_bytes(BytesMode::ForceAll);
	what.serialize(&mut to).map_err(io::Error::other)?;
	Ok(bytes)
}

pub(super) fn read<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
	rmp_serde::from_slice(bytes)
		.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::browse::FileContent;

	#[test]
	fn a_file_travels_as_it_is() {
		// Each byte there is, for none to be taken for something else.
		let bytes: Vec<u8> = (0..=255).cycle().take(70_000).collect();
		let packed = write(&Tell::Got(1, Some(Got::File(bytes.clone())))).unwrap();
		assert!(packed.len() < bytes.len() + 100);
		let Tell::Got(1, Some(Got::File(got))) = read(&packed).unwrap() else {
			panic!("it is something else");
		};
		assert_eq!(got, bytes);

		let image = FileContent::Image(bytes.into());
		let packed = write(&image).unwrap();
		assert_eq!(read::<FileContent>(&packed).unwrap(), image);
	}
}
