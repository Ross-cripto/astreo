//! The terminals and pages of the other computer, as they are here, and the one line by which all of
//! them and the engine of this one speak to it.

use std::{
	collections::HashMap,
	io,
	path::PathBuf,
	sync::{
		Arc, Mutex,
		atomic::{AtomicU64, Ordering},
		mpsc,
	},
	thread,
	time::Duration,
};

use async_channel::{Receiver, Sender};
use tokio::{
	sync::mpsc as queue,
	task::{AbortHandle, spawn_blocking, spawn_local},
};

use super::{
	remote::{FILE, SOON, lock},
	screens::ScreenChange,
	talk::{Ask, Got, Live, PageThere, Want, Whose},
	wire::Out,
};
use crate::{
	TaskId, Update,
	browser::{Act as PageAct, Answer, Far as FarPage, Page, Pointed, Spot, Viewport},
	reach::{BIGGEST, CopyFailure, Dropped, read_whole},
	terminal::{Act as TerminalAct, Far as FarTerminal, Screen, Size, Terminal},
};

/// How long the window waits for a text it needs at once.
const TEXT: Duration = Duration::from_secs(2);

/// What goes to the computer, from any thread, while there is a way to it.
#[derive(Default)]
pub(super) struct Line {
	pub(super) out: Mutex<Option<Arc<Out<Ask>>>>,
	pub(super) waiting: Mutex<HashMap<u64, mpsc::Sender<Got>>>,
	pub(super) last: AtomicU64,
}

/// A terminal of the other computer, as the window here has it.
pub(super) struct TerminalThere {
	id: u64,
	line: Arc<Line>,
	stays: Mutex<TerminalStays>,
}

/// What a terminal has to know again when the connection comes back.
#[derive(Clone, Copy, Default)]
struct TerminalStays {
	size: Option<Size>,
	colors: Option<([u8; 3], [u8; 3])>,
	focus: bool,
}

/// A page of the other computer, as the window here has it.
pub(super) struct WayToPage {
	id: u64,
	line: Arc<Line>,
	updates: Sender<Update>,
	stays: Mutex<PageStays>,
}

#[derive(Clone, Copy, Default)]
struct PageStays {
	view: Option<Viewport>,
	shown: bool,
	point: Option<Spot>,
}

struct Follows(AbortHandle);

pub(super) struct TerminalHere {
	pub(super) task: TaskId,
	pub(super) terminal: Arc<Terminal>,
	pub(super) there: Arc<TerminalThere>,
	pub(super) screens: Receiver<Arc<Screen>>,
	pub(super) changes: queue::UnboundedSender<ScreenChange>,
	/// It was told what stays, in this connection.
	pub(super) greeted: bool,
	_follows: Follows,
}

pub(super) struct PageHere {
	pub(super) of: Whose,
	pub(super) page: Arc<Page>,
	pub(super) way: Arc<WayToPage>,
	pub(super) pictures: queue::UnboundedSender<Vec<u8>>,
	pub(super) greeted: bool,
	_follows: Follows,
}

impl Line {
	/// False when it was not said, because there is no connection.
	pub(super) fn say(&self, ask: Ask) -> bool {
		let out = lock(&self.out);
		if let Some(out) = &*out {
			out.put(ask);
		}
		out.is_some()
	}

	/// Waits for the answer.
	pub(super) fn want(&self, want: Want, wait: Duration) -> Option<Got> {
		let number = self.last.fetch_add(1, Ordering::Relaxed);
		let (answer, answered) = mpsc::channel();
		lock(&self.waiting).insert(number, answer);
		let got = self
			.say(Ask::Want(number, want))
			.then(|| answered.recv_timeout(wait).ok())
			.flatten();
		lock(&self.waiting).remove(&number);
		got
	}

	pub(super) fn got(&self, number: u64, got: Option<Got>) {
		// Without an answer, who waits is told by what closes.
		if let (Some(waiting), Some(got)) = (lock(&self.waiting).remove(&number), got) {
			waiting.send(got).ok();
		}
	}

	pub(super) fn cut(&self) {
		lock(&self.out).take();
		lock(&self.waiting).clear();
	}
}

impl FarTerminal for Arc<TerminalThere> {
	fn act(&self, act: TerminalAct) {
		let mut stays = lock(&self.stays);
		match &act {
			TerminalAct::Resize(size) => stays.size = Some(*size),
			TerminalAct::Colors(ink, ground) => stays.colors = Some((*ink, *ground)),
			TerminalAct::Focus(focused) => stays.focus = *focused,
			_ => {}
		}
		drop(stays);
		// What is typed while there is no connection is for what was on the screen then, and it isn't
		// known any more what there is.
		self.line.say(Ask::Terminal(self.id, act));
	}

	fn selected_text(&self) -> Option<String> {
		match self.line.want(Want::SelectedText(self.id), TEXT)? {
			Got::Text(text) => Some(text),
			_ => None,
		}
	}
}

impl TerminalThere {
	pub(super) fn say_again(&self) {
		let stays = *lock(&self.stays);
		let size = stays.size.map(TerminalAct::Resize);
		let colors = (stays.colors).map(|(ink, ground)| TerminalAct::Colors(ink, ground));
		let focus = stays.focus.then_some(TerminalAct::Focus(true));
		for act in [size, colors, focus].into_iter().flatten() {
			self.line.say(Ask::Terminal(self.id, act));
		}
	}
}

impl FarPage for Arc<WayToPage> {
	fn act(&self, act: PageAct) {
		let mut stays = lock(&self.stays);
		match &act {
			PageAct::Resize(view) => stays.view = Some(*view),
			PageAct::Show(shown) => stays.shown = *shown,
			PageAct::Point(at) => stays.point = *at,
			_ => {}
		}
		drop(stays);
		let PageAct::Answer(Answer::Files(paths)) = act else {
			self.line.say(Ask::Page(self.id, act));
			return;
		};
		// They are of this computer, and the page is in the other.
		let there = self.clone();
		thread::spawn(move || {
			there.line.say(match read_all(paths) {
				Ok(files) => Ask::Files(there.id, files),
				Err(failure) => {
					(there.updates.try_send(Update::Failed(failure.into()))).ok();
					Ask::Page(there.id, PageAct::Answer(Answer::No))
				}
			});
		});
	}

	fn pick(&self, at: Spot) -> Option<Pointed> {
		match self.line.want(Want::Pick(self.id, at), SOON)? {
			Got::Pointed(pointed) => Some(*pointed),
			_ => None,
		}
	}

	fn download(&self, id: &str, from: u64) -> io::Result<Vec<u8>> {
		match (self.line).want(Want::Download(self.id, id.into(), from), FILE) {
			Some(Got::File(file)) => Ok(file),
			_ => Err(io::ErrorKind::NotFound.into()),
		}
	}
}

impl WayToPage {
	pub(super) fn say_again(&self) {
		let stays = *lock(&self.stays);
		let view = stays.view.map(PageAct::Resize);
		let shown = stays.shown.then_some(PageAct::Show(true));
		let point = stays.point.map(|at| PageAct::Point(Some(at)));
		for act in [view, shown, point].into_iter().flatten() {
			self.line.say(Ask::Page(self.id, act));
		}
	}
}

impl Drop for Follows {
	fn drop(&mut self) {
		self.0.abort();
	}
}

impl TerminalHere {
	pub(super) fn new(task: TaskId, id: u64, line: Arc<Line>) -> Self {
		let there = Arc::new(TerminalThere {
			id,
			line: line.clone(),
			stays: Mutex::default(),
		});
		let (show, screens) = async_channel::bounded(1);
		let (changes, mut coming) = queue::unbounded_channel::<ScreenChange>();
		let following = async move {
			let mut last: Option<Arc<Screen>> = None;
			while let Some(change) = coming.recv().await {
				// One that doesn't fit is of a connection that was cut, and a whole one comes after.
				if let Ok(screen) = change.after(last.as_deref()) {
					let screen = Arc::new(screen);
					last = Some(screen.clone());
					// The next one is asked for when somebody has looked at the one of before.
					if show.send(screen).await.is_err() {
						return;
					}
				}
				line.say(Ask::Seen(Live::Screen(id)));
			}
		};
		Self {
			task,
			terminal: Arc::new(Terminal::there(id, Box::new(there.clone()))),
			there,
			screens,
			changes,
			greeted: false,
			_follows: Follows(spawn_local(following).abort_handle()),
		}
	}
}

impl PageHere {
	pub(super) fn new(
		of: Whose,
		there: PageThere,
		line: Arc<Line>,
		updates: Sender<Update>,
	) -> Self {
		let id = there.id;
		let way = Arc::new(WayToPage {
			id,
			line: line.clone(),
			updates,
			stays: Mutex::default(),
		});
		let page = Page::there(id, there.scale, Box::new(way.clone()));
		let (pictures, mut coming) = queue::unbounded_channel::<Vec<u8>>();
		let following = {
			let page = page.clone();
			async move {
				while let Some(picture) = coming.recv().await {
					let page = page.clone();
					spawn_blocking(move || page.drawn(&picture)).await.ok();
					line.say(Ask::Seen(Live::Picture(id)));
				}
			}
		};
		Self {
			of,
			page,
			way,
			pictures,
			greeted: false,
			_follows: Follows(spawn_local(following).abort_handle()),
		}
	}
}

/// What a page asked for, with their names. All of them go in one piece.
fn read_all(paths: Vec<PathBuf>) -> Result<Vec<(String, Vec<u8>)>, CopyFailure> {
	let mut room = BIGGEST;
	let files = paths.into_iter().map(|path| {
		let Dropped::Picture { name, bytes } = read_whole(&path, room)? else {
			return Err(CopyFailure::NotAFile { path });
		};
		room -= bytes.len() as u64;
		Ok((name, bytes.to_vec()))
	});
	files.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn what_a_page_asks_for_goes_only_if_all_of_it_fits() {
		let folder = tempfile::tempdir().unwrap();
		let [small, big] = ["small", "big"].map(|name| folder.path().join(name));
		std::fs::write(&small, "a").unwrap();
		let file = std::fs::File::create(&big).unwrap();
		file.set_len(BIGGEST).unwrap();
		let read = read_all(vec![small.clone()]).unwrap();
		assert_eq!(read, [("small".into(), b"a".to_vec())]);
		let failure = read_all(vec![small, big.clone()]).unwrap_err();
		assert_eq!(failure, CopyFailure::TooBig { path: big });
	}
}
