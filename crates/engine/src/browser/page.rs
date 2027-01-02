//! The page on screen: what the browser says of it, and what is asked of it.

use std::{
	collections::HashMap,
	fmt, fs,
	io::{self, Write},
	mem,
	path::{Path, PathBuf},
	sync::{
		Arc, Mutex,
		atomic::{AtomicU64, Ordering},
		mpsc::{self, RecvTimeoutError},
	},
	time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
	control::{Refusal, Touch},
	frame::{self, Frame},
	input::{Input, Key, Modifiers, MouseButton, Spot},
	pipe::{CallError, Heard, Line, lock},
	point::{self, Pointed},
};
use crate::clients::Viewer;

/// What each page starts with.
pub(super) const BLANK: &str = "about:blank";
/// The name of our world in each page, which nobody else uses.
pub(super) const WORLD: &str = "astreo";
/// How a page that moves is sent. What is lost isn't seen until it stops, and then it is sent whole.
const QUICK: u8 = 88;
/// With pictures closer than this, the page is moving.
const MOVING: Duration = Duration::from_millis(70);
const STILL: Duration = Duration::from_millis(160);
/// How long after a press of the person the page can write in their clipboard or print. A busy
/// computer takes a while to do what was pressed.
const JUST_NOW: Duration = Duration::from_secs(8);
const MOST_DOWNLOADS: usize = 20;
/// In bytes. A page could fill the disk with one that never ends.
const LARGEST_DOWNLOAD: f64 = if cfg!(test) { 1e6 } else { 1e9 };
/// More text than this in a question or a list is not for a person.
const LONGEST: usize = 4000;
const MOST_OPTIONS: usize = 5000;

/// Something in the page, in its own pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
	pub x: f64,
	pub y: f64,
	pub width: f64,
	pub height: f64,
}

/// How big the page is, in its own pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
	pub width: u32,
	pub height: u32,
	/// As a phone: it is touched, and the page is told so.
	pub phone: bool,
	/// The person has the app in dark colours.
	pub dark: bool,
}

/// What there is to know of a page besides its picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sight {
	pub address: String,
	pub loading: bool,
	pub can_go_back: bool,
	pub can_go_forward: bool,
	/// The shape of the pointer, with the name that CSS gives it.
	pub pointer: Arc<str>,
	/// Where what is written goes, if the page waits for it.
	pub caret: Option<Area>,
	pub asks: Option<Asks>,
	/// What is under the pointer while the person points at something.
	pub pointed: Option<Arc<Pointed>>,
	/// What the bot that has the page touched last.
	pub touched: Option<Touch>,
	pub downloads: Vec<Download>,
	pub trouble: Option<Trouble>,
}

/// What the page waits for. In a browser with a window, it would be a window of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Asks {
	Alert {
		text: String,
	},
	Confirm {
		text: String,
	},
	Prompt {
		text: String,
		value: String,
	},
	/// It has something unsaved and the person is leaving.
	Leave,
	List(List),
	Color {
		value: String,
	},
	Files {
		several: bool,
	},
}

/// The options of a field where one is chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct List {
	/// The field.
	pub place: Area,
	pub options: Vec<Choice>,
	pub chosen: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
	pub text: String,
	pub group: Option<String>,
	pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
	/// What was written, if it was asked for, or the colour.
	Yes(Option<String>),
	No,
	/// Which option of the list.
	Choice(usize),
	Files(Vec<PathBuf>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Download {
	pub id: String,
	/// What the page calls it. Only for reading: it isn't a path.
	pub name: String,
	/// Where it is once it has arrived whole. It goes with the browser, unless it is kept elsewhere.
	pub file: Option<PathBuf>,
	pub failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trouble {
	/// The page broke. Loading it again brings it back.
	Crashed,
	/// The browser ended, and another has to be opened.
	Ended,
}

/// It isn't the address of a page of the web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAPage;

/// Who can touch the page, and see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hands {
	#[default]
	Person,
	Bot,
}

/// What is done to a page by who looks at it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Act {
	Resize(Viewport),
	Show(bool),
	Go(String),
	Reload,
	StopLoading,
	Back,
	Forward,
	Input(Input),
	Answer(Answer),
	Point(Option<Spot>),
	ForgetDownload(String),
}

/// The way to a page that is open in another computer.
pub(crate) trait Far: Send + Sync {
	fn act(&self, act: Act);
	/// It waits for the answer, as the one below.
	fn pick(&self, at: Spot) -> Option<Pointed>;
	/// What comes after what there is already, and nothing at the end.
	fn download(&self, id: &str, from: u64) -> io::Result<Vec<u8>>;
}

/// A picture as the browser sends it: in base64, a PNG or a JPEG.
#[derive(Clone)]
pub(crate) struct Raw {
	/// Greater than that of the one before.
	pub number: u64,
	pub picture: Arc<str>,
}

/// A page of a browser that someone else keeps open: once it ends, asking does nothing.
pub struct Page {
	/// Different from any other of this run of Astreo.
	id: u64,
	far: Option<Box<dyn Far>>,
	pub(super) line: Line,
	state: Mutex<State>,
	frame: Mutex<Option<Frame>>,
	/// The last one, for those who look from another computer.
	raw: Mutex<Option<Raw>>,
	watchers: Mutex<Vec<Sender<()>>>,
	/// `None` once the browser ended.
	pictures: Mutex<Option<mpsc::Sender<Picture>>>,
	scripts: Scripts,
	downloads: PathBuf,
	scale: f32,
	/// It is the page of a bot, now or when the person gives it back.
	of_bot: bool,
	/// Held by whoever acts as the bot, so the page doesn't change hands in the middle.
	acting: Mutex<()>,
}

pub(super) struct Picture {
	session: String,
	number: i64,
	picture: String,
}

pub(super) struct Scripts {
	/// For our world in each page.
	pub page: String,
	/// For the world of the page.
	pub world: String,
}

struct State {
	sight: Sight,
	hands: Hands,
	/// How many times the page changed hands.
	turn: u64,
	/// The bot was stopped from sending a form, and it doesn't know yet.
	stopped: bool,
	/// What is open, the last one on screen: a page can open another that closes by itself.
	tabs: Vec<Tab>,
	view: Viewport,
	/// Those who look, and what each has room for.
	viewers: HashMap<Viewer, Looking>,
	/// Who pressed something last.
	presses: Viewer,
	cast: Cast,
	/// The last time that the person pressed something.
	pressed_at: Option<Instant>,
	/// Where the last press was, which tells where a frame of another site is.
	pressed: Spot,
	asked_by: Option<AskedBy>,
	flows: [Flow; 3],
	/// Where the person points.
	pointing: Option<Spot>,
	/// The browser is saying what is at some place.
	looking: bool,
	/// It is for who pressed.
	copied: Option<(Viewer, String)>,
}

#[derive(Clone, Copy, Default)]
struct Looking {
	shown: bool,
	view: Option<Viewport>,
}

impl State {
	fn is_shown(&self) -> bool {
		self.viewers.values().any(|viewer| viewer.shown)
	}
}

struct Tab {
	session: String,
	/// The same name as its main frame.
	target: String,
	address: String,
	loading: bool,
	crashed: bool,
	/// It doesn't answer until its process has started, and one that is sent somewhere before that
	/// breaks.
	started: bool,
	/// Where to go once it has started.
	next: Option<String>,
}

/// Who waits for the answer of the person.
enum AskedBy {
	Dialog { session: String },
	Script { session: String, context: i64 },
	Files { session: String, node: i64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cast {
	Off,
	Sharp,
	Quick,
}

/// Something of which only the last matters. While the browser is at one, the next ones wait as one.
#[derive(Default)]
struct Flow {
	busy: bool,
	next: Option<Value>,
}

#[derive(Clone, Copy)]
enum Stream {
	Move,
	Wheel,
	Size,
}

impl Stream {
	fn method(self) -> &'static str {
		match self {
			Self::Move | Self::Wheel => "Input.dispatchMouseEvent",
			Self::Size => "Emulation.setDeviceMetricsOverride",
		}
	}
}

impl fmt::Debug for Page {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let address = &lock(&self.state).sight.address;
		f.debug_tuple("Page").field(address).finish()
	}
}

/// What the person does is heard by the page that is on screen, in the order it is done.
impl Page {
	pub(super) fn new(
		line: Line,
		scripts: Scripts,
		downloads: PathBuf,
		scale: f32,
		view: Viewport,
		hands: Hands,
	) -> (Arc<Self>, mpsc::Receiver<Picture>) {
		static LAST: AtomicU64 = AtomicU64::new(0);

		let (pictures, taken) = mpsc::channel();
		let page = Arc::new(Self {
			id: LAST.fetch_add(1, Ordering::Relaxed),
			far: None,
			line,
			state: Mutex::new(State {
				sight: Sight::default(),
				hands,
				turn: 0,
				stopped: false,
				tabs: Vec::new(),
				view,
				viewers: HashMap::new(),
				presses: Viewer::default(),
				cast: Cast::Off,
				pressed_at: None,
				pressed: Spot::default(),
				asked_by: None,
				flows: Default::default(),
				pointing: None,
				looking: false,
				copied: None,
			}),
			frame: Mutex::default(),
			raw: Mutex::default(),
			watchers: Mutex::default(),
			pictures: Mutex::new(Some(pictures)),
			scripts,
			downloads,
			scale,
			of_bot: hands == Hands::Bot,
			acting: Mutex::default(),
		});
		(page, taken)
	}

	/// One that no browser of this computer moves.
	fn unmoved(scale: f32, hands: Hands, far: Option<Box<dyn Far>>) -> Self {
		let scripts = Scripts {
			page: String::new(),
			world: String::new(),
		};
		let view = Viewport {
			width: 1,
			height: 1,
			phone: false,
			dark: true,
		};
		let line = Line::to_nobody();
		let (page, _) = Self::new(line, scripts, PathBuf::new(), scale, view, hands);
		let page = Arc::into_inner(page).expect("nobody else has it yet");
		Self { far, ..page }
	}

	/// One that no browser moves, with its picture in PNG.
	#[cfg(any(test, feature = "sample"))]
	pub(crate) fn still(picture: &[u8], scale: f32, hands: Hands, sight: Sight) -> Arc<Self> {
		let page = Self::unmoved(scale, hands, None);
		lock(&page.state).sight = sight;
		*lock(&page.frame) = super::frame::png(picture);
		Arc::new(page)
	}

	/// One that is open in another computer, with the number it has there.
	pub(crate) fn there(id: u64, scale: f32, far: Box<dyn Far>) -> Arc<Self> {
		let page = Self::unmoved(scale, Hands::default(), Some(far));
		Arc::new(Self { id, ..page })
	}

	/// What the other computer says of it.
	pub(crate) fn told(&self, sight: Sight, hands: Hands) {
		let mut state = lock(&self.state);
		state.sight = sight;
		state.hands = hands;
		drop(state);
		self.changed();
	}

	/// What the person copied in the other computer is for the clipboard of this one.
	pub(crate) fn copied(&self, text: String) {
		lock(&self.state).copied = Some((Viewer::HERE, text));
		self.changed();
	}

	/// A picture that came from the other computer, as it left the browser.
	pub(crate) fn drawn(&self, picture: &[u8]) {
		if let Some(frame) = frame::read(picture) {
			*lock(&self.frame) = Some(frame);
			self.changed();
		}
	}

	pub(crate) fn id(&self) -> u64 {
		self.id
	}

	/// The last picture, unless it is the one of that number.
	pub(crate) fn raw_after(&self, number: u64) -> Option<Raw> {
		lock(&self.raw).clone().filter(|raw| raw.number > number)
	}

	pub(crate) fn take_copied_as(&self, viewer: Viewer) -> Option<String> {
		let mut state = lock(&self.state);
		let copied = state.copied.take_if(|(of, _)| *of == viewer);
		copied.map(|(_, text)| text)
	}

	/// Does it for who looks from somewhere else.
	pub(crate) fn act_as(self: &Arc<Self>, viewer: Viewer, act: Act) {
		match act {
			Act::Resize(view) => self.resize_as(viewer, view),
			Act::Show(shown) => self.show_as(viewer, shown),
			Act::Go(address) => _ = self.go(&address),
			Act::Reload => self.reload(),
			Act::StopLoading => self.stop_loading(),
			Act::Back => self.back(),
			Act::Forward => self.forward(),
			Act::Input(input) => self.input_as(viewer, input),
			Act::Answer(answer) => self.answer(answer),
			Act::Point(at) => self.point(at),
			Act::ForgetDownload(id) => self.forget_download(&id),
		}
	}

	/// Who looked from somewhere else doesn't any more.
	pub(crate) fn left_by(&self, viewer: Viewer) {
		self.show_as(viewer, false);
		lock(&self.state).viewers.remove(&viewer);
	}

	/// Files that came from another computer, for the page that asks for some. They go with the
	/// browser.
	pub(crate) fn given(&self, files: Vec<(String, Vec<u8>)>) -> io::Result<()> {
		static LAST: AtomicU64 = AtomicU64::new(0);

		let mut paths = Vec::new();
		for (name, bytes) in files {
			let folder = format!("given-{}", LAST.fetch_add(1, Ordering::Relaxed));
			let folder = self.downloads.join(folder);
			fs::create_dir_all(&folder)?;
			// Only the name of a file, whatever else it brings.
			let name = Path::new(&name).file_name().unwrap_or("file".as_ref());
			let path = folder.join(name);
			fs::write(&path, bytes)?;
			paths.push(path);
		}
		self.answer(Answer::Files(paths));
		Ok(())
	}

	/// Leaves it where the person wants it. It waits for the disk, or for the other computer.
	pub fn keep_download(&self, id: &str, to: &Path) -> io::Result<()> {
		let Some(far) = &self.far else {
			return fs::copy(self.downloaded_file(id)?, to).map(|_| ());
		};
		// Beside it, so that what was there stays when this one doesn't get here whole.
		let mut name = to.file_name().unwrap_or_default().to_owned();
		name.push(".part");
		let half = to.with_file_name(name);
		let bring = || {
			let mut file = fs::File::create(&half)?;
			let mut from = 0;
			loop {
				let part = far.download(id, from)?;
				if part.is_empty() {
					return fs::rename(&half, to);
				}
				from += part.len() as u64;
				file.write_all(&part)?;
			}
		};
		bring().inspect_err(|_| {
			fs::remove_file(&half).ok();
		})
	}

	pub(crate) fn downloaded_file(&self, id: &str) -> io::Result<PathBuf> {
		let state = lock(&self.state);
		let mut downloads = state.sight.downloads.iter();
		let known = downloads.find(|known| known.id == id);
		let file = known.and_then(|known| known.file.clone());
		file.ok_or_else(|| io::ErrorKind::NotFound.into())
	}

	pub(super) fn is_there(&self) -> bool {
		lock(&self.state).tabs.last().is_some_and(|tab| tab.started)
	}

	#[cfg(test)]
	pub(super) fn session(&self) -> Option<String> {
		lock(&self.state).top()
	}

	#[cfg(test)]
	pub(super) fn break_it(&self) {
		self.on_top("Page.crash", json!({}));
	}

	pub(super) fn close_pictures(&self) {
		lock(&self.pictures).take();
	}

	/// Says each time there is something new to look at. It brings nothing with it.
	pub fn watch(&self) -> Receiver<()> {
		let (tell, told) = async_channel::bounded(1);
		lock(&self.watchers).push(tell);
		told
	}

	pub fn sight(&self) -> Sight {
		lock(&self.state).sight.clone()
	}

	/// The last picture, for whoever takes it first. There is none until something moves again.
	pub fn take_frame(&self) -> Option<Frame> {
		lock(&self.frame).take()
	}

	/// What the person just copied in the page, for their clipboard.
	pub fn take_copied(&self) -> Option<String> {
		self.take_copied_as(Viewer::default())
	}

	/// How many pixels of the screen there are in one of the page.
	pub fn scale(&self) -> f32 {
		self.scale
	}

	pub fn hands(&self) -> Hands {
		lock(&self.state).hands
	}

	/// Gives the page to the person or to its bot. Who had it can't do anything more with it.
	pub fn give(&self, hands: Hands) {
		if !self.of_bot {
			return;
		}
		let _acting = lock(&self.acting);
		let mut state = lock(&self.state);
		if state.hands == hands {
			return;
		}
		state.hands = hands;
		state.turn += 1;
		state.sight.touched = None;
		state.pressed_at = None;
		drop(state);
		self.changed();
	}

	/// Which turn of the bot it is, if it has the page and, with one given, if it is still that one.
	pub(super) fn bot_turn(&self, turn: Option<u64>) -> Result<u64, Refusal> {
		let state = lock(&self.state);
		let same = turn.is_none_or(|turn| turn == state.turn);
		if state.hands == Hands::Bot && same {
			Ok(state.turn)
		} else {
			Err(Refusal::Taken)
		}
	}

	/// Does something as the bot, whole or not at all. It must not wait for the browser.
	pub(super) fn as_bot<T>(
		self: &Arc<Self>,
		turn: u64,
		act: impl FnOnce(&Arc<Self>) -> T,
	) -> Result<T, Refusal> {
		let _acting = lock(&self.acting);
		self.bot_turn(Some(turn))?;
		Ok(act(self))
	}

	/// Whether the bot tried to send a form since the last time this was asked.
	pub(super) fn take_stopped(&self) -> bool {
		mem::take(&mut lock(&self.state).stopped)
	}

	pub(super) fn touched_by_bot(&self, turn: u64, touch: Option<Touch>) -> Result<(), Refusal> {
		self.bot_turn(Some(turn))?;
		lock(&self.state).sight.touched = touch;
		self.changed();
		Ok(())
	}

	pub fn resize(self: &Arc<Self>, view: Viewport) {
		if let Some(far) = &self.far {
			return far.act(Act::Resize(view));
		}
		self.resize_as(Viewer::default(), view);
	}

	fn resize_as(self: &Arc<Self>, viewer: Viewer, view: Viewport) {
		let mut state = lock(&self.state);
		state.viewers.entry(viewer).or_default().view = Some(view);
		let old = mem::replace(&mut state.view, view);
		if old == view {
			return;
		}
		let Some(session) = state.top() else {
			return;
		};
		drop(state);
		if (old.width, old.height, old.phone) != (view.width, view.height, view.phone) {
			self.stream(Stream::Size, metrics(view));
		}
		if (old.phone, old.dark) != (view.phone, view.dark) {
			self.dress(&session, view);
		}
	}

	/// Pictures are only made while someone looks.
	pub fn show(&self, shown: bool) {
		if let Some(far) = &self.far {
			return far.act(Act::Show(shown));
		}
		self.show_as(Viewer::default(), shown);
	}

	fn show_as(&self, viewer: Viewer, shown: bool) {
		let mut state = lock(&self.state);
		state.viewers.entry(viewer).or_default().shown = shown;
		if shown {
			// Who looks now may have missed the last one.
			self.cast(&mut state, Cast::Sharp);
		} else if !state.is_shown() {
			self.cast(&mut state, Cast::Off);
		}
	}

	/// Loads the page at that address, which has to be of the web.
	pub fn go(&self, address: &str) -> Result<(), NotAPage> {
		let address = web_address(address).ok_or(NotAPage)?;
		if let Some(far) = &self.far {
			far.act(Act::Go(address));
			return Ok(());
		}
		if let Some(tab) = lock(&self.state).tabs.last_mut() {
			if tab.started {
				self.take_to(&tab.session, &address);
			} else {
				tab.next = Some(address);
			}
		}
		Ok(())
	}

	fn take_to(&self, session: &str, address: &str) {
		self.line
			.send(session, "Page.navigate", json!({"url": address}));
	}

	fn started(&self, session: &str) {
		let mut state = lock(&self.state);
		let tab = state.tabs.iter_mut().find(|tab| tab.session == session);
		if let Some(tab) = tab {
			tab.started = true;
			if let Some(address) = tab.next.take() {
				self.take_to(session, &address);
			}
		}
	}

	pub fn reload(&self) {
		if let Some(far) = &self.far {
			return far.act(Act::Reload);
		}
		self.on_top("Page.reload", json!({}));
	}

	pub fn stop_loading(&self) {
		if let Some(far) = &self.far {
			return far.act(Act::StopLoading);
		}
		self.on_top("Page.stopLoading", json!({}));
	}

	pub fn back(self: &Arc<Self>) {
		if let Some(far) = &self.far {
			return far.act(Act::Back);
		}
		self.travel(-1);
	}

	pub fn forward(self: &Arc<Self>) {
		if let Some(far) = &self.far {
			return far.act(Act::Forward);
		}
		self.travel(1);
	}

	fn travel(self: &Arc<Self>, by: i64) {
		let Some(session) = lock(&self.state).top() else {
			return;
		};
		let page = self.clone();
		let of = session.clone();
		self.line.ask(
			&session,
			"Page.getNavigationHistory",
			json!({}),
			move |history| {
				let Ok(history) = history else {
					return;
				};
				let at = history["currentIndex"].as_i64().unwrap_or_default() + by;
				match usize::try_from(at)
					.ok()
					.and_then(|at| history["entries"].get(at))
				{
					Some(entry) => page.line.send(
						&of,
						"Page.navigateToHistoryEntry",
						json!({"entryId": entry["id"]}),
					),
					// Before its first page there is the one that opened it.
					None if by < 0 => page.close_top(),
					None => {}
				}
			},
		);
	}

	fn close_top(&self) {
		let state = lock(&self.state);
		if let [.., _, top] = &state.tabs[..] {
			let target = json!({"targetId": top.target});
			self.line.send("", "Target.closeTarget", target);
		}
	}

	/// What the person does. The page of a bot doesn't hear it until they take it.
	pub fn input(self: &Arc<Self>, input: Input) {
		if let Some(far) = &self.far {
			return far.act(Act::Input(input));
		}
		self.input_as(Viewer::default(), input);
	}

	fn input_as(self: &Arc<Self>, viewer: Viewer, input: Input) {
		if self.hands() == Hands::Person {
			if matches!(input, Input::Press { .. } | Input::KeyDown { .. }) {
				let mut state = lock(&self.state);
				state.pressed_at = Some(Instant::now());
				state.presses = viewer;
				let view = state.viewers.get(&viewer).and_then(|looking| looking.view);
				drop(state);
				// It is as big as where somebody does something with it.
				if let Some(view) = view {
					self.resize_as(viewer, view);
				}
			}
			self.act(input);
		}
	}

	pub(super) fn act(self: &Arc<Self>, input: Input) {
		match input {
			Input::Move {
				at,
				held,
				modifiers,
			} => {
				let mut event = json!({
					"type": "mouseMoved",
					"x": at.x,
					"y": at.y,
					"modifiers": modifiers.bits(),
				});
				if let Some(held) = held {
					event["button"] = held.name().into();
					event["buttons"] = held.bit().into();
				}
				self.stream(Stream::Move, event);
			}
			Input::Leave => {
				let event = json!({"type": "mouseMoved", "x": -1, "y": -1});
				self.stream(Stream::Move, event);
			}
			Input::Press {
				at,
				button,
				clicks,
				modifiers,
			} => {
				lock(&self.state).pressed = at;
				let event = click("mousePressed", at, button, clicks, modifiers.bits());
				self.on_top("Input.dispatchMouseEvent", event);
			}
			Input::Release {
				at,
				button,
				clicks,
				modifiers,
			} => self.release(at, button, clicks, modifiers, |_| {}),
			Input::Wheel {
				at,
				x,
				y,
				modifiers,
			} => {
				let event = json!({
					"type": "mouseWheel",
					"x": at.x,
					"y": at.y,
					"deltaX": -x,
					"deltaY": -y,
					"modifiers": modifiers.bits(),
				});
				self.stream(Stream::Wheel, event);
			}
			Input::KeyDown { key, held } => {
				self.on_top("Input.dispatchKeyEvent", key.event(true, held));
			}
			Input::KeyUp(key) => self.on_top("Input.dispatchKeyEvent", key.event(false, false)),
			Input::Text(text) => self.on_top("Input.insertText", json!({"text": text})),
			Input::Composing(text) => {
				let end = text.encode_utf16().count();
				let composing = json!({"text": text, "selectionStart": end, "selectionEnd": end});
				self.on_top("Input.imeSetComposition", composing);
			}
			Input::Paste(text) => self.paste(text),
		}
	}

	/// `done` runs once the page has heard it, and all that was pressed before.
	pub(super) fn release(
		&self,
		at: Spot,
		button: MouseButton,
		clicks: usize,
		modifiers: Modifiers,
		done: impl FnOnce(Result<Value, CallError>) + Send + 'static,
	) {
		let event = click("mouseReleased", at, button, clicks, modifiers.bits());
		if let Some(session) = lock(&self.state).top() {
			self.line
				.ask(&session, "Input.dispatchMouseEvent", event, done);
		}
	}

	/// A whole press of a key.
	pub(super) fn press_key(self: &Arc<Self>, key: Key) {
		self.act(Input::KeyDown {
			key: key.clone(),
			held: false,
		});
		self.act(Input::KeyUp(key));
	}

	/// The page is offered it first, as when it comes from the clipboard.
	fn paste(self: &Arc<Self>, text: String) {
		let page = self.clone();
		let script = format!("astreo.paste({})", Value::from(text.as_str()));
		self.in_page(script, move |taken| {
			if !matches!(taken, Ok(Value::Bool(true))) {
				page.on_top("Input.insertText", json!({"text": text}));
			}
		});
	}

	pub fn answer(&self, answer: Answer) {
		if let Some(far) = &self.far {
			return far.act(Act::Answer(answer));
		}
		let mut state = lock(&self.state);
		let (Some(asks), Some(by)) = (state.sight.asks.take(), state.asked_by.take()) else {
			return;
		};
		drop(state);
		self.reply(asks, by, answer);
		self.changed();
	}

	fn reply(&self, asks: Asks, by: AskedBy, answer: Answer) {
		match by {
			AskedBy::Dialog { session } => {
				let mut reply = json!({"accept": matches!(answer, Answer::Yes(_))});
				if let (Asks::Prompt { .. }, Answer::Yes(Some(text))) = (asks, answer) {
					reply["promptText"] = text.into();
				}
				self.line
					.send(&session, "Page.handleJavaScriptDialog", reply);
			}
			AskedBy::Files { session, node } => {
				// Saying nothing is how a person closes the window without choosing.
				if let Answer::Files(files) = answer {
					let files: Vec<_> = files.iter().filter_map(|file| file.to_str()).collect();
					let choice = json!({"files": files, "backendNodeId": node});
					self.line.send(&session, "DOM.setFileInputFiles", choice);
				}
			}
			AskedBy::Script { session, context } => {
				let script = match answer {
					Answer::Choice(index) => format!("astreo.choose({index})"),
					Answer::Yes(Some(color)) => format!("astreo.color({})", Value::from(color)),
					_ => return,
				};
				let script =
					json!({"expression": script, "contextId": context, "userGesture": true});
				self.line.send(&session, "Runtime.evaluate", script);
			}
		}
	}

	/// Starts or stops following the pointer to tell what is under it.
	pub fn point(self: &Arc<Self>, at: Option<Spot>) {
		if let Some(far) = &self.far {
			return far.act(Act::Point(at));
		}
		let mut state = lock(&self.state);
		state.pointing = at;
		match at {
			Some(at) if !state.looking => {
				state.looking = true;
				drop(state);
				self.look_under(at);
			}
			Some(_) => {}
			None => {
				if state.sight.pointed.take().is_some() {
					drop(state);
					self.changed();
				}
			}
		}
	}

	fn look_under(self: &Arc<Self>, at: Spot) {
		let page = self.clone();
		self.in_page(point::under(at), move |found| {
			let pointed = found.ok().and_then(|found| point::read(&found));
			let mut state = lock(&page.state);
			// The pointer may have gone on meanwhile.
			let next = state.pointing.filter(|last| *last != at);
			state.looking = next.is_some();
			let pointed = pointed.map(Arc::new);
			let new = state.pointing.is_some() && state.sight.pointed != pointed;
			if new {
				state.sight.pointed = pointed;
			}
			drop(state);
			if new {
				page.changed();
			}
			if let Some(next) = next {
				page.look_under(next);
			}
		});
	}

	/// Everything that can be told of what is at that place, with a picture of it. It waits for the
	/// browser: never in the thread of the window or of the engine.
	pub fn pick(self: &Arc<Self>, at: Spot, project: &Path) -> Option<Pointed> {
		if let Some(far) = &self.far {
			return far.pick(at);
		}
		let wait = Duration::from_secs(5);
		let (tell, told) = mpsc::sync_channel(1);
		self.in_page(point::under(at), move |found| {
			let _ = tell.send(found);
		});
		let mut pointed = point::read(&told.recv_timeout(wait).ok()?.ok()?)?;
		let session = lock(&self.state).top()?;
		// Only the world of the page knows what its framework notes in it.
		let script =
			json!({"expression": point::source(at), "returnByValue": true, "silent": true});
		if let Ok(found) = self.line.call(&session, "Runtime.evaluate", script, wait) {
			point::add_source(&mut pointed, &found["result"]["value"], project);
		}
		pointed.picture = self.photo(Some(pointed.place));
		Some(pointed)
	}

	/// A picture of the page for someone who was told of it, in PNG. It waits for the browser.
	pub(crate) fn picture(&self) -> Option<Vec<u8>> {
		let view = lock(&self.state).view;
		self.photo(Some(Area {
			x: 0.,
			y: 0.,
			width: view.width.into(),
			height: view.height.into(),
		}))
	}

	/// A picture of the page as it is drawn, or of a part of it, in PNG. It waits for the browser.
	pub(super) fn photo(&self, part: Option<Area>) -> Option<Vec<u8>> {
		use base64::{Engine as _, prelude::BASE64_STANDARD};

		let state = lock(&self.state);
		let (session, view) = (state.top()?, state.view);
		drop(state);
		let mut options = json!({"format": "png", "optimizeForSpeed": true});
		if let Some(part) = part {
			const AROUND: f64 = 8.;
			// The companies make smaller what is longer, and don't take what weighs too much.
			const LONGEST: f64 = 1600.;
			let (left, top) = ((part.x - AROUND).max(0.), (part.y - AROUND).max(0.));
			let right = (part.x + part.width + AROUND).min(view.width.into());
			let bottom = (part.y + part.height + AROUND).min(view.height.into());
			if right <= left || bottom <= top {
				return None;
			}
			let scroll = json!({"expression": "[scrollX, scrollY]", "returnByValue": true});
			let wait = Duration::from_secs(5);
			let scroll = self
				.line
				.call(&session, "Runtime.evaluate", scroll, wait)
				.ok()?;
			let scrolled = |index: usize| scroll["result"]["value"][index].as_f64().unwrap_or(0.);
			options["clip"] = json!({
				"x": left + scrolled(0),
				"y": top + scrolled(1),
				"width": right - left,
				"height": bottom - top,
				"scale": (LONGEST / (right - left).max(bottom - top) / f64::from(self.scale)).min(1.),
			});
		}
		let wait = Duration::from_secs(10);
		let photo = self
			.line
			.call(&session, "Page.captureScreenshot", options, wait)
			.ok()?;
		BASE64_STANDARD.decode(photo["data"].as_str()?).ok()
	}

	/// Takes it out of the list. Its file goes with the browser.
	pub fn forget_download(&self, id: &str) {
		if let Some(far) = &self.far {
			return far.act(Act::ForgetDownload(id.to_owned()));
		}
		lock(&self.state)
			.sight
			.downloads
			.retain(|known| known.id != id);
		self.changed();
	}

	fn on_top(&self, method: &str, params: Value) {
		if let Some(session) = lock(&self.state).top() {
			self.line.send(&session, method, params);
		}
	}

	/// Runs something of ours in the page on screen, in our own world.
	pub(super) fn in_page(
		self: &Arc<Self>,
		script: String,
		done: impl FnOnce(Result<Value, CallError>) + Send + 'static,
	) {
		let top = lock(&self.state)
			.tabs
			.last()
			.map(|top| (top.session.clone(), top.target.clone()));
		let Some((session, target)) = top else {
			return done(Err(CallError::Ended));
		};
		let world = json!({"frameId": target, "worldName": WORLD});
		let page = self.clone();
		let of = session.clone();
		// It gives the one that is there, which changes with each page that loads.
		let ready = move |world: Result<Value, CallError>| match world {
			Err(error) => done(Err(error)),
			Ok(world) => {
				let script = json!({
					"expression": script,
					"contextId": world["executionContextId"],
					"returnByValue": true,
					"awaitPromise": true,
				});
				page.line
					.ask(&of, "Runtime.evaluate", script, move |found| {
						done(found.and_then(|mut found| {
							if found.get("exceptionDetails").is_some() {
								let why = found["exceptionDetails"].to_string();
								return Err(CallError::Refused(why));
							}
							Ok(found["result"]["value"].take())
						}));
					});
			}
		};
		self.line
			.ask(&session, "Page.createIsolatedWorld", world, ready);
	}

	fn stream(self: &Arc<Self>, stream: Stream, params: Value) {
		let mut state = lock(&self.state);
		let flow = &mut state.flows[stream as usize];
		if flow.busy {
			flow.next = Some(match (stream, flow.next.take()) {
				(Stream::Wheel, Some(before)) => together(&before, params),
				_ => params,
			});
			return;
		}
		flow.busy = true;
		let Some(session) = state.top() else {
			state.flows[stream as usize] = Flow::default();
			return;
		};
		drop(state);
		let page = self.clone();
		self.line.ask(&session, stream.method(), params, move |_| {
			let mut state = lock(&page.state);
			let flow = &mut state.flows[stream as usize];
			flow.busy = false;
			let next = flow.next.take();
			if matches!(stream, Stream::Size) && next.is_none() && state.cast != Cast::Off {
				// The browser can forget to send the picture with the new size.
				let cast = state.cast;
				page.cast(&mut state, cast);
			}
			drop(state);
			if let Some(next) = next {
				page.stream(stream, next);
			}
		});
	}

	fn changed(&self) {
		// A full one has not looked yet, and then it will see this too.
		lock(&self.watchers).retain(|watcher| {
			!matches!(
				watcher.try_send(()),
				Err(async_channel::TrySendError::Closed(()))
			)
		});
	}
}

/// What the browser says.
impl Page {
	pub(super) fn hear(self: &Arc<Self>, heard: Heard) {
		let (session, method, params) = match heard {
			Heard::Frame {
				session,
				number,
				picture,
			} => {
				let picture = Picture {
					session,
					number,
					picture,
				};
				if let Some(pictures) = &*lock(&self.pictures) {
					// If who draws them is gone, so is the browser.
					let _ = pictures.send(picture);
				}
				return;
			}
			Heard::Event {
				session,
				method,
				params,
			} => (session, method, params),
		};
		match method.as_str() {
			"Target.attachedToTarget" => self.attached(&params),
			"Target.detachedFromTarget" => self.detached(text(&params["sessionId"])),
			"Inspector.targetCrashed" => self.update(&session, |tab| tab.crashed = true),
			"Page.frameStartedLoading" => {
				self.update_main(&session, &params, |tab| tab.loading = true);
			}
			"Page.frameStoppedLoading" => {
				self.update_main(&session, &params, |tab| tab.loading = false);
				self.look_at_history(&session);
			}
			"Page.frameNavigated" => {
				let frame = &params["frame"];
				if frame.get("parentId").is_none() {
					let address = text(frame.get("unreachableUrl").unwrap_or(&frame["url"]));
					let address = address + frame["urlFragment"].as_str().unwrap_or_default();
					self.navigated(&session, address);
				}
			}
			"Page.navigatedWithinDocument" => {
				let address = text(&params["url"]);
				self.update_main(&session, &params, |tab| tab.address = address);
				self.look_at_history(&session);
			}
			"Page.javascriptDialogOpening" => {
				let message = short(&params["message"]);
				let asks = match params["type"].as_str() {
					Some("confirm") => Asks::Confirm { text: message },
					Some("prompt") => Asks::Prompt {
						text: message,
						value: short(&params["defaultPrompt"]),
					},
					Some("beforeunload") => Asks::Leave,
					_ => Asks::Alert { text: message },
				};
				self.ask_person(asks, AskedBy::Dialog { session });
			}
			"Page.javascriptDialogClosed" => {
				let mut state = lock(&self.state);
				if matches!(state.asked_by, Some(AskedBy::Dialog { .. })) {
					state.asked_by = None;
					state.sight.asks = None;
					drop(state);
					self.changed();
				}
			}
			"Page.fileChooserOpened" => {
				if let Some(node) = params["backendNodeId"].as_i64() {
					let several = params["mode"] == "selectMultiple";
					self.ask_person(Asks::Files { several }, AskedBy::Files { session, node });
				}
			}
			"Fetch.requestPaused" => {
				let method = params["request"]["method"].as_str().unwrap_or_default();
				let request = &params["requestId"];
				let mut state = lock(&self.state);
				if state.hands == Hands::Person || ["GET", "HEAD"].contains(&method) {
					let go_on = json!({"requestId": request});
					return self.line.send(&session, "Fetch.continueRequest", go_on);
				}
				// It is a form that sends what it has, however it was made to.
				state.stopped = true;
				let stop = json!({"requestId": request, "errorReason": "Aborted"});
				self.line.send(&session, "Fetch.failRequest", stop);
			}
			"Runtime.bindingCalled" => self.page_tells(session, &params),
			"Browser.downloadWillBegin" => {
				let (id, name) = (text(&params["guid"]), short(&params["suggestedFilename"]));
				let mut state = lock(&self.state);
				if state.sight.downloads.len() >= MOST_DOWNLOADS {
					drop(state);
					let cancel = json!({"guid": id});
					self.line.send("", "Browser.cancelDownload", cancel);
					return;
				}
				state.sight.downloads.push(Download {
					id,
					name,
					file: None,
					failed: false,
				});
				drop(state);
				self.changed();
			}
			"Browser.downloadProgress" => {
				let (id, state) = (text(&params["guid"]), params["state"].as_str());
				match state {
					Some("completed") => self.downloaded(&id, Some(self.downloads.join(&id))),
					Some("canceled") => self.downloaded(&id, None),
					_ if self.of_bot
						&& params["receivedBytes"].as_f64() > Some(LARGEST_DOWNLOAD) =>
					{
						let cancel = json!({"guid": id});
						self.line.send("", "Browser.cancelDownload", cancel);
					}
					_ => {}
				}
			}
			_ => {}
		}
	}

	pub(super) fn ended(&self) {
		let mut state = lock(&self.state);
		state.tabs.clear();
		state.asked_by = None;
		state.cast = Cast::Off;
		state.sight = Sight {
			address: mem::take(&mut state.sight.address),
			trouble: Some(Trouble::Ended),
			..Sight::default()
		};
		drop(state);
		self.changed();
	}

	fn attached(self: &Arc<Self>, params: &Value) {
		let (session, target) = (text(&params["sessionId"]), &params["targetInfo"]);
		let kind = target["type"].as_str().unwrap_or_default();
		if kind != "page" && kind != "iframe" {
			// A worker has nothing to show, and what it asks for goes out as the rest.
			self.line
				.send(&session, "Runtime.runIfWaitingForDebugger", json!({}));
			let leave = json!({"sessionId": session});
			return self.line.send("", "Target.detachFromTarget", leave);
		}
		let send = |method: &str, params: Value| self.line.send(&session, method, params);
		send("Page.enable", json!({}));
		send(
			"Target.setAutoAttach",
			json!({
				"autoAttach": true,
				"waitForDebuggerOnStart": true,
				"flatten": true,
				"filter": [{"type": "iframe"}],
			}),
		);
		send(
			"Page.addScriptToEvaluateOnNewDocument",
			json!({"source": self.scripts.world, "runImmediately": true}),
		);
		// Without it a script has no way to call us.
		send("Runtime.enable", json!({}));
		send(
			"Runtime.addBinding",
			json!({"name": "astreoTell", "executionContextName": WORLD}),
		);
		send(
			"Page.addScriptToEvaluateOnNewDocument",
			json!({"source": self.scripts.page, "worldName": WORLD, "runImmediately": true}),
		);
		send(
			"Page.setInterceptFileChooserDialog",
			json!({"enabled": true}),
		);
		if self.of_bot {
			let pages = json!([{"resourceType": "Document", "requestStage": "Request"}]);
			send("Fetch.enable", json!({"patterns": pages}));
		}
		if kind == "page" {
			send("Inspector.enable", json!({}));
			send(
				"Emulation.setFocusEmulationEnabled",
				json!({"enabled": true}),
			);
			let mut state = lock(&self.state);
			let (view, before) = (state.view, state.top());
			send("Emulation.setDeviceMetricsOverride", metrics(view));
			self.dress(&session, view);
			if let Some(before) = before {
				self.line.send(&before, "Page.stopScreencast", json!({}));
			}
			state.tabs.push(Tab {
				session: session.clone(),
				target: text(&target["targetId"]),
				address: text(&target["url"]),
				loading: false,
				crashed: false,
				started: false,
				next: None,
			});
			self.top_changed(&mut state);
			drop(state);
			self.changed();
		}
		let page = self.clone();
		let of = session.clone();
		let started = move |_| page.started(&of);
		self.line.ask(
			&session,
			"Runtime.runIfWaitingForDebugger",
			json!({}),
			started,
		);
	}

	/// How the page is told that it is in a phone, and in the dark.
	fn dress(&self, session: &str, view: Viewport) {
		let scheme = if view.dark { "dark" } else { "light" };
		self.line.send(
			session,
			"Emulation.setEmulatedMedia",
			json!({"features": [{"name": "prefers-color-scheme", "value": scheme}]}),
		);
		let touch = json!({"enabled": view.phone, "maxTouchPoints": 5});
		self.line
			.send(session, "Emulation.setTouchEmulationEnabled", touch);
		self.line.send(
			session,
			"Emulation.setEmitTouchEventsForMouse",
			json!({"enabled": view.phone, "configuration": "mobile"}),
		);
	}

	fn detached(self: &Arc<Self>, session: String) {
		let mut state = lock(&self.state);
		let was_top = state.tabs.last().is_some_and(|tab| tab.session == session);
		state.tabs.retain(|tab| tab.session != session);
		if was_top {
			self.top_changed(&mut state);
			let empty = state.tabs.is_empty();
			drop(state);
			if empty {
				let blank = json!({"url": BLANK});
				self.line.send("", "Target.createTarget", blank);
			}
			self.changed();
		}
	}

	/// What was asked and what was on its way was for the page that was on screen.
	fn top_changed(&self, state: &mut State) {
		state.sight.asks = None;
		state.asked_by = None;
		state.sight.caret = None;
		state.sight.pointed = None;
		state.sight.touched = None;
		state.flows = Default::default();
		state.refresh();
		state.cast = Cast::Off;
		if state.is_shown() {
			self.cast(state, Cast::Sharp);
		}
		if let Some(session) = state.top() {
			self.line.send(&session, "Page.bringToFront", json!({}));
		}
	}

	fn update(&self, session: &str, change: impl FnOnce(&mut Tab)) {
		let mut state = lock(&self.state);
		let Some(tab) = state.tabs.iter_mut().find(|tab| tab.session == session) else {
			return;
		};
		change(tab);
		let before = state.sight.clone();
		state.refresh();
		if state.sight != before {
			drop(state);
			self.changed();
		}
	}

	fn update_main(&self, session: &str, params: &Value, change: impl FnOnce(&mut Tab)) {
		let frame = params["frameId"].as_str();
		self.update(session, |tab| {
			if frame == Some(&tab.target) {
				change(tab);
			}
		});
	}

	fn navigated(self: &Arc<Self>, session: &str, address: String) {
		{
			let mut state = lock(&self.state);
			if state.tabs.last().is_some_and(|tab| tab.session == session) {
				// A dialog closes by itself and says so.
				if !matches!(state.asked_by, Some(AskedBy::Dialog { .. })) {
					state.asked_by = None;
					state.sight.asks = None;
				}
				state.sight.caret = None;
				state.sight.pointed = None;
				state.sight.touched = None;
				state.sight.pointer = "".into();
			}
		}
		self.update(session, |tab| {
			tab.address = address;
			tab.crashed = false;
		});
		self.look_at_history(session);
	}

	fn look_at_history(self: &Arc<Self>, session: &str) {
		let page = self.clone();
		let of = session.to_owned();
		let look = move |history: Result<Value, CallError>| {
			let Ok(history) = history else {
				return;
			};
			let at = history["currentIndex"].as_u64().unwrap_or_default() as usize;
			let entries = history["entries"].as_array().map_or(0, Vec::len);
			// The blank page that each one starts with is not a place to go back to.
			let first = usize::from(history["entries"][0]["url"] == BLANK);
			// The first page can arrive before the browser has begun to tell of them.
			page.update(&of, |tab| {
				if let Some(address) = history["entries"][at]["url"].as_str()
					&& tab.address == BLANK
				{
					tab.address = address.to_owned();
				}
			});
			let mut state = lock(&page.state);
			if state.top().as_ref() != Some(&of) {
				return;
			}
			let back = at > first || state.tabs.len() > 1;
			let forward = at + 1 < entries;
			if (state.sight.can_go_back, state.sight.can_go_forward) != (back, forward) {
				state.sight.can_go_back = back;
				state.sight.can_go_forward = forward;
				drop(state);
				page.changed();
			}
		};
		self.line
			.ask(session, "Page.getNavigationHistory", json!({}), look);
	}

	/// Only one thing is asked at a time. What doesn't get to the person has no for an answer.
	fn ask_person(&self, asks: Asks, by: AskedBy) {
		let mut state = lock(&self.state);
		let session = match &by {
			AskedBy::Dialog { session } | AskedBy::Files { session, .. } => session,
			AskedBy::Script { session, .. } => session,
		};
		// A frame of another site has a session of its own, which isn't in the list.
		let hidden = state
			.tabs
			.iter()
			.rev()
			.skip(1)
			.any(|tab| tab.session == *session);
		// A bot has other ways for these, and files are not its to give.
		let of_person = matches!(
			asks,
			Asks::List(_) | Asks::Color { .. } | Asks::Files { .. }
		);
		let hidden = hidden || (of_person && state.hands == Hands::Bot);
		let before = (state.sight.asks.take(), state.asked_by.take());
		if hidden {
			(state.sight.asks, state.asked_by) = before;
			drop(state);
			return self.reply(asks, by, Answer::No);
		}
		state.sight.asks = Some(asks);
		state.asked_by = Some(by);
		drop(state);
		if let (Some(asks), Some(by)) = before {
			self.reply(asks, by, Answer::No);
		}
		self.changed();
	}

	fn page_tells(self: &Arc<Self>, session: String, params: &Value) {
		let Some(told) = params["payload"]
			.as_str()
			.and_then(|told| serde_json::from_str::<Value>(told).ok())
		else {
			return;
		};
		let context = params["executionContextId"].as_i64().unwrap_or_default();
		let by = AskedBy::Script { session, context };
		match told["kind"].as_str() {
			Some("pointer") => {
				lock(&self.state).sight.pointer = short(&told["shape"]).into();
				self.changed();
			}
			Some("caret") => {
				lock(&self.state).sight.caret = area(&told["place"]);
				self.changed();
			}
			Some("list") => {
				let Some(mut place) = area(&told["place"]) else {
					return;
				};
				if let Some(at) = told["at"].as_object() {
					let inside = |name: &str| at.get(name).and_then(Value::as_f64).unwrap_or(0.);
					let pressed = lock(&self.state).pressed;
					// In a frame of another site, the place is counted from the frame.
					let moved = (pressed.x - inside("x"), pressed.y - inside("y"));
					let own = told["own"] == true;
					if own {
						(place.x, place.y) = (place.x + moved.0, place.y + moved.1);
					}
				}
				let options = told["options"].as_array().into_iter().flatten();
				let options = options
					.take(MOST_OPTIONS)
					.map(|option| Choice {
						text: short(&option["text"]),
						group: option["group"].as_str().map(|_| short(&option["group"])),
						disabled: option["disabled"] == true,
					})
					.collect();
				let chosen = told["chosen"].as_u64().map(|index| index as usize);
				let list = List {
					place,
					options,
					chosen,
				};
				self.ask_person(Asks::List(list), by);
			}
			Some("color") => {
				let value = short(&told["value"]);
				self.ask_person(Asks::Color { value }, by);
			}
			Some("copied") => {
				let state = lock(&self.state);
				let asked = state
					.pressed_at
					.is_some_and(|when| when.elapsed() < JUST_NOW);
				if asked && state.hands == Hands::Person {
					let of = state.presses;
					drop(state);
					let text = told["text"].as_str();
					lock(&self.state).copied = text.map(|text| (of, text.to_owned()));
					self.changed();
				}
			}
			Some("print") => self.print(),
			_ => {}
		}
	}

	/// Printing makes a file, as the window of a browser would offer.
	fn print(self: &Arc<Self>) {
		let state = lock(&self.state);
		let recent = state
			.pressed_at
			.is_some_and(|when| when.elapsed() < JUST_NOW);
		let Some(session) = state.top().filter(|_| recent) else {
			return;
		};
		let of_page = state.sight.address.clone();
		drop(state);
		let page = self.clone();
		let options = json!({"printBackground": true, "preferCSSPageSize": true});
		self.line
			.ask(&session, "Page.printToPDF", options, move |printed| {
				use base64::{Engine as _, prelude::BASE64_STANDARD};

				let Some(content) = printed
					.ok()
					.and_then(|printed| BASE64_STANDARD.decode(printed["data"].as_str()?).ok())
				else {
					return;
				};
				let last = of_page.split(['?', '#']).next().unwrap_or_default();
				let last = last.trim_end_matches('/').rsplit('/').next();
				let name = last.filter(|name| !name.is_empty()).unwrap_or("page");
				let id = format!("print-{:x}", crate::browser::unique());
				let file = page.downloads.join(&id);
				let saved = std::fs::write(&file, content).is_ok();
				lock(&page.state).sight.downloads.push(Download {
					id,
					name: format!("{}.pdf", name.trim_end_matches(".html")),
					file: saved.then_some(file),
					failed: !saved,
				});
				page.changed();
			});
	}

	fn downloaded(&self, id: &str, file: Option<PathBuf>) {
		let mut state = lock(&self.state);
		if let Some(known) = state
			.sight
			.downloads
			.iter_mut()
			.find(|known| known.id == id)
		{
			known.failed = file.is_none();
			known.file = file;
			drop(state);
			self.changed();
		}
	}

	/// Starting to send them also sends the one there is now.
	fn cast(&self, state: &mut State, cast: Cast) {
		let before = mem::replace(&mut state.cast, cast);
		let Some(session) = state.top() else {
			return;
		};
		if before != Cast::Off {
			// It doesn't change how it sends them while it does.
			self.line.send(&session, "Page.stopScreencast", json!({}));
		}
		if cast == Cast::Off {
			return;
		}
		let mut options = json!({"maxWidth": 16384, "maxHeight": 16384});
		if cast == Cast::Quick {
			options["format"] = "jpeg".into();
			options["quality"] = QUICK.into();
		} else {
			options["format"] = "png".into();
		}
		self.line.send(&session, "Page.startScreencast", options);
	}

	/// Turns what the browser sends into pictures, in a thread of its own.
	pub(super) fn draw(&self, pictures: &mpsc::Receiver<Picture>) {
		let mut last: Option<Instant> = None;
		let mut close = 0;
		loop {
			let quick = lock(&self.state).cast == Cast::Quick;
			let picture = if quick {
				pictures.recv_timeout(STILL)
			} else {
				pictures.recv().map_err(|_| RecvTimeoutError::Disconnected)
			};
			let mut picture = match picture {
				Ok(picture) => picture,
				Err(RecvTimeoutError::Timeout) => {
					let mut state = lock(&self.state);
					if state.cast == Cast::Quick {
						self.cast(&mut state, Cast::Sharp);
					}
					close = 0;
					continue;
				}
				Err(RecvTimeoutError::Disconnected) => return,
			};
			self.got(&picture);
			// Only the last one is worth the work.
			while let Ok(newer) = pictures.try_recv() {
				self.got(&newer);
				picture = newer;
			}
			let now = Instant::now();
			close = match last {
				Some(last) if now - last < MOVING => close + 1,
				_ => 0,
			};
			last = Some(now);
			let (here, away) = {
				let mut state = lock(&self.state);
				if state.top().as_ref() != Some(&picture.session) {
					continue;
				}
				if close >= 2 && state.cast == Cast::Sharp {
					self.cast(&mut state, Cast::Quick);
				}
				let looks = |here| {
					let mut viewers = state.viewers.iter();
					viewers.any(|(of, it)| it.shown && (*of == Viewer::default()) == here)
				};
				(looks(true), looks(false))
			};
			if away {
				let mut raw = lock(&self.raw);
				let number = raw.as_ref().map_or(0, |raw| raw.number) + 1;
				let picture = picture.picture.as_str().into();
				*raw = Some(Raw { number, picture });
			}
			if here && let Some(frame) = frame::decode(&picture.picture) {
				*lock(&self.frame) = Some(frame);
			}
			if here || away {
				self.changed();
			}
		}
	}

	fn got(&self, picture: &Picture) {
		let number = json!({"sessionId": picture.number});
		self.line
			.send(&picture.session, "Page.screencastFrameAck", number);
	}
}

impl State {
	fn top(&self) -> Option<String> {
		self.tabs.last().map(|tab| tab.session.clone())
	}

	fn refresh(&mut self) {
		if let Some(tab) = self.tabs.last() {
			self.sight.address = tab.address.clone();
			self.sight.loading = tab.loading;
			self.sight.trouble = tab.crashed.then_some(Trouble::Crashed);
		}
	}
}

/// The address, if it is of the web: the browser would open files and pages of its own too.
pub(super) fn web_address(address: &str) -> Option<String> {
	let address = address.trim();
	let (scheme, rest) = address.split_once("://")?;
	let web = ["http", "https"]
		.iter()
		.any(|web| scheme.eq_ignore_ascii_case(web));
	let clean = !address
		.chars()
		.any(|letter| letter.is_control() || letter.is_whitespace());
	(web && clean && !rest.is_empty()).then(|| address.to_owned())
}

fn metrics(view: Viewport) -> Value {
	json!({
		"width": view.width.max(1),
		"height": view.height.max(1),
		// The one the browser started with. Another would not be in its pictures.
		"deviceScaleFactor": 0,
		"mobile": view.phone,
	})
}

fn click(kind: &str, at: Spot, button: MouseButton, clicks: usize, modifiers: u8) -> Value {
	let held = if kind == "mousePressed" {
		button.bit()
	} else {
		0
	};
	json!({
		"type": kind,
		"x": at.x,
		"y": at.y,
		"button": button.name(),
		"buttons": held,
		"clickCount": clicks,
		"modifiers": modifiers,
	})
}

/// Two turns of the wheel as one.
fn together(before: &Value, mut after: Value) -> Value {
	for name in ["deltaX", "deltaY"] {
		let sum = before[name].as_f64().unwrap_or(0.) + after[name].as_f64().unwrap_or(0.);
		after[name] = sum.into();
	}
	after
}

fn text(value: &Value) -> String {
	value.as_str().unwrap_or_default().to_owned()
}

fn short(value: &Value) -> String {
	let text = value.as_str().unwrap_or_default();
	text.chars().take(LONGEST).collect()
}

pub(super) fn area(value: &Value) -> Option<Area> {
	let number = |name: &str| value[name].as_f64().filter(|number| number.is_finite());
	Some(Area {
		x: number("x")?,
		y: number("y")?,
		width: number("width")?,
		height: number("height")?,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Another computer that gives its file in parts, and is gone when they end.
	struct Parts(Vec<&'static str>);

	impl Far for Parts {
		fn act(&self, _: Act) {}

		fn pick(&self, _: Spot) -> Option<Pointed> {
			None
		}

		fn download(&self, _: &str, from: u64) -> io::Result<Vec<u8>> {
			let mut at = 0;
			for part in &self.0 {
				if at == from {
					return Ok(part.as_bytes().to_vec());
				}
				at += part.len() as u64;
			}
			Err(io::ErrorKind::NotConnected.into())
		}
	}

	#[test]
	fn a_download_of_another_computer_is_kept_whole_or_not_at_all() {
		let folder = tempfile::tempdir().unwrap();
		let to = folder.path().join("report.csv");
		let keep = |parts| {
			let page = Page::unmoved(1., Hands::Person, Some(Box::new(Parts(parts))));
			page.keep_download("1", &to)
		};
		keep(vec!["one,", "two", ""]).unwrap();
		assert_eq!(fs::read_to_string(&to).unwrap(), "one,two");
		keep(vec!["three,"]).unwrap_err();
		assert_eq!(fs::read_to_string(&to).unwrap(), "one,two");
		assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
	}

	#[test]
	fn only_the_web_is_opened() {
		assert!(web_address("http://localhost:5173/a?b#c").is_some());
		assert!(web_address(" https://example.com ").is_some());
		for other in [
			"file:///etc/hosts",
			"chrome://settings",
			"view-source:http://localhost",
			"javascript:alert(1)",
			"localhost:3000",
			"http://",
			"http://a b",
		] {
			assert_eq!(web_address(other), None, "{other}");
		}
	}
}
