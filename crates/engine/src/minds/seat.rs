//! A bot that is awake, in a thread of its own: its session, the turn it is in and its tools.

use std::{
	any::Any,
	collections::VecDeque,
	fs::File,
	io::Read,
	mem,
	path::{Path, PathBuf},
	process::Command,
	sync::{
		Arc, Mutex,
		atomic::{AtomicBool, AtomicU32, Ordering},
		mpsc::{Receiver, RecvTimeoutError, Sender},
	},
	thread::{self, JoinHandle},
	time::{Duration, Instant, SystemTime},
};

use super::{
	act::{self, Hands},
	inputs::{self, Kind},
	look::Ground,
	place::{Nest, Stop, judge},
	scene::{self, Scene, scene},
	web::Web,
	words,
};
use crate::{
	Agent, BotId, Duty, Entry, Language, ProjectId, Role, Step,
	agent::{Attachment, Doing, Live, Mode, Now, Quota, Session, Start, Told, Trouble},
	bots::{Heard, Power, Snag, Turn, Verdict, Voice, Why},
	reach::{Brought, Found, MOST_OF_ONE, Part, Written, hand},
	tools::{Call, Reply, Server},
};

/// A place to think: the box, and what starts the agent in it.
pub(super) struct Ready {
	pub command: Command,
	/// Where the way to its tools is made, which the box lets through.
	pub folder: PathBuf,
	/// The box itself. All that runs in it ends with it.
	pub wall: Box<dyn Any + Send>,
}

pub(super) type Bring = Arc<dyn Fn(Agent, &Nest) -> Result<Ready, Stop> + Send + Sync>;

/// A bot, or what one answers where the harness of a project is made.
pub(super) type Key = (BotId, Option<ProjectId>);

pub(super) enum Note {
	Think(Box<Turn>, Voice),
	Stop,
	/// The person looks at it.
	Open(Voice),
	Leave,
	Brought(u64, Role, Box<Result<Ready, Stop>>),
	Live(u64, Box<Live>),
	Call(u64, Call),
	/// A tool that took its time has answered.
	Answered(u64),
	Sleep,
	End,
}

/// The times that are waited for. The tests can't wait as much.
#[derive(Clone, Copy, Debug)]
pub(super) struct Times {
	/// The person looks at many bots when they look for one.
	pub wakes: Duration,
	/// How long it stays awake once nobody looks at it.
	pub sleeps: Duration,
	/// What was said before using a tool comes another way, and could come later.
	pub holds: Duration,
	/// After its turn is over, what it takes to stop it and then to give it up.
	pub stops: Duration,
	pub gives_up: Duration,
	/// The longest turn.
	pub longest: Duration,
	/// How long its browser stays open once nobody looks at it, and when the person has the control.
	pub closes: Duration,
	pub lends: Duration,
}

impl Default for Times {
	fn default() -> Self {
		Self {
			wakes: Duration::from_millis(600),
			sleeps: Duration::from_secs(3 * 60),
			holds: Duration::from_millis(60),
			stops: Duration::from_secs(4),
			gives_up: Duration::from_secs(12),
			longest: Duration::from_secs(40 * 60),
			closes: Duration::from_secs(10 * 60),
			lends: Duration::from_secs(60 * 60),
		}
	}
}

/// The ones that are awake with nothing to do and nobody looking, the oldest first.
#[derive(Default)]
pub(super) struct Idle(Mutex<VecDeque<(Key, Sender<Note>)>>);

impl Idle {
	const MOST: usize = 3;

	fn add(&self, key: Key, notes: Sender<Note>) {
		let Ok(mut idle) = self.0.lock() else {
			return;
		};
		idle.retain(|(known, _)| *known != key);
		idle.push_back((key, notes));
		if idle.len() > Self::MOST
			&& let Some((_, notes)) = idle.pop_front()
		{
			notes.send(Note::Sleep).ok();
		}
	}

	fn remove(&self, key: Key) {
		if let Ok(mut idle) = self.0.lock() {
			idle.retain(|(known, _)| *known != key);
		}
	}
}

/// What a session was started with. With something else it has to be another one.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
	role: Role,
	kind: Kind,
	language: Language,
}

/// A session that is up. The fields go in the order they have to end.
struct Up {
	session: Session,
	_server: Server,
	_wall: Box<dyn Any + Send>,
	shape: Shape,
	live: Option<Box<Live>>,
	/// How many messages it was given.
	given: usize,
	/// The card it has.
	card: Option<String>,
	/// What it has said of what it spends, which is counted once.
	tokens: u64,
	quota: Option<Quota>,
	/// It was told that its turn is over, and since when it has to be quiet.
	over: Option<(Instant, bool)>,
}

impl Up {
	fn is_quiet(&self) -> bool {
		let Some(live) = &self.live else {
			return false;
		};
		let heard = live.conversation.entries.iter();
		let heard = heard.filter(|entry| matches!(***entry, Entry::Person { .. }));
		match live.now {
			Now::Idle { trouble: None } => live.unsent.is_empty() && heard.count() >= self.given,
			Now::Idle { .. } | Now::Gone { .. } => true,
			_ => false,
		}
	}

	/// It keeps what it could not send, and would send it again with the next thing.
	fn is_broken(&self) -> bool {
		let now = self.live.as_ref().map(|live| &live.now);
		matches!(now, Some(Now::Idle { trouble: Some(_) } | Now::Gone { .. }))
	}
}

#[derive(Default)]
enum Stage {
	#[default]
	Asleep,
	Waking(Shape),
	Awake(Up),
}

/// The turn it is in.
struct Task {
	turn: Turn,
	hands: Hands,
	since: Instant,
	/// How much was told of each thing it said.
	told: Vec<usize>,
	webs: usize,
	/// It has said something after the last tool it used.
	said: bool,
	doing: String,
	/// It was given to a session. The one that it has may be for before.
	given: bool,
	/// Who can still be tried.
	left: VecDeque<Role>,
	/// The one that the person wants for it, which can be the last of those.
	chosen: Option<Agent>,
	/// Why the ones before could not, for when nobody can.
	stop: Option<Stop>,
	tried_again: bool,
	/// The tools it uses, in their order. The first ones may already be running.
	calls: VecDeque<(Instant, Call)>,
	running: usize,
}

pub(super) struct Seat {
	pub key: Key,
	pub nest: Nest,
	pub bring: Bring,
	pub web: Option<Arc<Web>>,
	pub times: Times,
	pub idle: Arc<Idle>,
	pub own: Sender<Note>,
	stage: Stage,
	/// Which session this is: what an older one says is for nobody.
	generation: u64,
	task: Option<Task>,
	/// Somebody to ask the engine with when there is no turn.
	voice: Option<Voice>,
	watched: bool,
	/// When to wake, if the person goes on looking at it.
	wakes: Option<Instant>,
	/// Since when nobody needs it.
	rests: Option<Instant>,
	/// The same for its browser, which stays open for longer.
	unseen: Option<Instant>,
	ending: Vec<JoinHandle<()>>,
}

impl Seat {
	pub fn new(
		key: Key,
		nest: Nest,
		bring: Bring,
		web: Option<Arc<Web>>,
		times: Times,
		idle: Arc<Idle>,
		own: Sender<Note>,
	) -> Self {
		Self {
			key,
			nest,
			bring,
			web,
			times,
			idle,
			own,
			stage: Stage::Asleep,
			generation: 0,
			task: None,
			voice: None,
			watched: false,
			wakes: None,
			rests: None,
			unseen: None,
			ending: Vec::new(),
		}
	}

	pub fn run(mut self, notes: &Receiver<Note>) {
		loop {
			let note = match self.next_time() {
				Some(at) => notes.recv_timeout(at.saturating_duration_since(Instant::now())),
				None => notes.recv().map_err(|_| RecvTimeoutError::Disconnected),
			};
			match note {
				Ok(Note::End) | Err(RecvTimeoutError::Disconnected) => break,
				Ok(note) => self.take(note),
				Err(RecvTimeoutError::Timeout) => {}
			}
			self.look_at_the_time();
		}
		self.leave_task();
		self.idle.remove(self.key);
		self.sleep();
		self.close_web();
		for ending in self.ending.drain(..) {
			ending.join().ok();
		}
		// What was still running could have opened it.
		if let Some(web) = &self.web {
			web.close(None);
			web.end();
		}
	}

	fn close_web(&mut self) {
		if let Some(web) = self.web.clone().filter(|web| web.page().is_some()) {
			web.close(self.voice.as_ref());
			self.ending.retain(|ending| !ending.is_finished());
			self.ending.push(thread::spawn(move || web.end()));
		}
	}

	/// When its browser closes by itself.
	fn closes(&self) -> Option<Instant> {
		let page = self.web.as_ref()?.page()?;
		let open_for = match page.hands() {
			crate::browser::Hands::Bot => self.times.closes,
			crate::browser::Hands::Person => self.times.lends,
		};
		Some(self.unseen? + open_for)
	}

	/// When there is something to do even if nobody says anything.
	fn next_time(&self) -> Option<Instant> {
		let call = self.task.as_ref().and_then(|task| {
			let (at, call) = task.calls.front().filter(|_| task.running == 0)?;
			Some(*at + task.holds(call, &self.times))
		});
		let longest = (self.task.as_ref()).map(|task| task.since + self.times.longest);
		let over = match &self.stage {
			Stage::Awake(up) => up.over.map(|(since, stopped)| {
				since
					+ if stopped {
						self.times.gives_up
					} else {
						self.times.stops
					}
			}),
			_ => None,
		};
		let sleeps = self.rests.map(|since| since + self.times.sleeps);
		[call, longest, over, self.wakes, sleeps, self.closes()]
			.into_iter()
			.flatten()
			.min()
	}

	fn take(&mut self, note: Note) {
		match note {
			Note::Think(turn, voice) => self.begin(*turn, voice),
			Note::Stop => self.end_task(None),
			Note::Open(voice) => {
				self.voice = Some(voice);
				self.watched = true;
				self.wakes = Some(Instant::now() + self.times.wakes);
				self.rests = None;
				self.unseen = None;
				self.idle.remove(self.key);
			}
			Note::Leave => {
				self.watched = false;
				self.wakes = None;
				self.rest();
			}
			Note::Brought(generation, role, ready) if generation == self.generation => {
				self.start(role, *ready);
			}
			Note::Brought(_, _, ready) => self.let_go(ready),
			Note::Live(generation, live) if generation == self.generation => self.hear(live),
			Note::Call(generation, call) => {
				if let Some(task) = &mut self.task
					&& generation == self.generation
					&& task.given
				{
					task.calls.push_back((Instant::now(), call));
				} else {
					reply(call, Reply::failed(act::TOO_LATE));
				}
			}
			Note::Answered(generation) => {
				if generation == self.generation
					&& let Some(task) = &mut self.task
				{
					task.running = task.running.saturating_sub(1);
				}
			}
			Note::Sleep if self.task.is_none() && !self.watched => self.sleep(),
			Note::Live(..) | Note::Sleep | Note::End => {}
		}
	}

	fn look_at_the_time(&mut self) {
		let now = Instant::now();
		self.use_tools(now);
		if (self.task.as_ref()).is_some_and(|task| now >= task.since + self.times.longest) {
			self.end_task(Some(Stop {
				why: Snag::Other,
				detail: "it took too long".into(),
			}));
		}
		if let Stage::Awake(up) = &mut self.stage
			&& let Some((since, stopped)) = up.over
		{
			if up.is_quiet() {
				up.over = None;
				self.give();
			} else if stopped && now >= since + self.times.gives_up {
				self.sleep();
				self.wake();
			} else if !stopped && now >= since + self.times.stops {
				up.session.stop();
				up.over = Some((since, true));
			}
		}
		if self.wakes.take_if(|at| now >= *at).is_some() {
			// If it does not work, the next turn says why.
			self.wake();
		}
		if self
			.rests
			.is_some_and(|since| now >= since + self.times.sleeps)
		{
			self.idle.remove(self.key);
			self.sleep();
		}
		if self.closes().is_some_and(|at| now >= at) {
			self.close_web();
		}
	}

	fn begin(&mut self, turn: Turn, voice: Voice) {
		self.end_task(None);
		self.rests = None;
		self.unseen = None;
		self.idle.remove(self.key);
		self.voice = Some(voice.clone());
		self.task = Some(Task {
			hands: Hands {
				voice,
				why: turn.why.clone(),
				job: turn.job,
				told: match turn.chosen {
					true => "".into(),
					false => own_words(&turn.text).into(),
				},
				kind: Kind::default(),
				nest: self.nest.clone(),
				spoke: Arc::new(AtomicBool::new(false)),
				over: Arc::new(AtomicBool::new(false)),
				read: Arc::default(),
				opened: Arc::new(AtomicU32::new(0)),
				web: self.web.clone(),
				to_bring: Arc::default(),
			},
			turn,
			since: Instant::now(),
			told: Vec::new(),
			webs: 0,
			said: false,
			doing: String::new(),
			given: false,
			left: VecDeque::new(),
			chosen: None,
			stop: None,
			tried_again: false,
			calls: VecDeque::new(),
			running: 0,
		});
		if let Some(scene) = self.scene()
			&& let Some(task) = &mut self.task
		{
			task.left = scene.thinks.into();
			task.chosen = Some(scene.chosen);
		}
		self.wake();
		self.give();
	}

	/// How everything is now. There is none when the bot or the engine is gone.
	fn scene(&self) -> Option<Scene> {
		let (bot, harness) = self.key;
		let turn = self.task.as_ref().map(|task| task.turn.clone());
		let voice = self.voice.as_ref()?;
		voice.look(move |state, _| scene(state, bot, turn.as_ref(), harness))?
	}

	/// Has the session that it needs now, or brings it.
	fn wake(&mut self) {
		let Some(scene) = self.scene() else {
			return;
		};
		let role = match &self.task {
			Some(task) => task.left.front().cloned(),
			None => scene.thinks.first().cloned(),
		};
		let Some(role) = role else {
			return;
		};
		if let Some((_, why)) = scene.stopped.iter().find(|(agent, _)| *agent == role.agent) {
			let (why, detail) = (why.clone(), String::new());
			self.end_task(Some(Stop { why, detail }));
			return;
		}
		let shape = Shape {
			role,
			kind: Kind {
				browses: self.web.is_some() && !crate::browser::installed().is_empty(),
				..scene.kind
			},
			language: scene.language,
		};
		let known = match &self.stage {
			Stage::Asleep => None,
			Stage::Waking(shape) => Some(shape),
			Stage::Awake(up) => Some(&up.shape),
		};
		if known == Some(&shape) {
			return;
		}
		self.sleep();
		let (generation, role) = (self.generation, shape.role.clone());
		self.stage = Stage::Waking(shape);
		let (bring, nest, own) = (self.bring.clone(), self.nest.clone(), self.own.clone());
		thread::spawn(move || {
			let ready = bring(role.agent, &nest);
			own.send(Note::Brought(generation, role, Box::new(ready)))
				.ok();
		});
	}

	/// The box is up: the agent begins in it.
	fn start(&mut self, role: Role, ready: Result<Ready, Stop>) {
		let Stage::Waking(shape) = mem::take(&mut self.stage) else {
			return;
		};
		let Ready {
			command,
			folder,
			wall,
		} = match ready {
			Ok(ready) => ready,
			Err(stop) => {
				self.went_wrong(stop);
				return;
			}
		};
		let generation = self.generation;
		let own = Mutex::new(self.own.clone());
		let server = Server::open(&folder, inputs::tools(shape.kind), move |call| {
			if let Ok(own) = own.lock() {
				own.send(Note::Call(generation, call)).ok();
			}
		});
		let server = match server {
			Ok(server) => server,
			Err(error) => {
				self.went_wrong(Stop {
					why: Snag::Other,
					detail: format!("its tools could not be given to it: {error}"),
				});
				return;
			}
		};
		let start = Start {
			agent: role.agent,
			folder: self.nest.folder.clone(),
			boxed: true,
			mode: Mode::Careful,
			judge: Some(judge(shape.kind.searches)),
			instructions: Some(words::instructions(shape.kind, shape.language)),
			tools: Some(server.door()),
			hosts: None,
			bare: true,
			strange: false,
			model: role.model.as_deref().map(Into::into),
			effort: Some(role.effort),
			duty: Duty::default(),
			session: None,
			conversation: Arc::default(),
			answered: Vec::new(),
			said: Vec::new(),
			unfinished: false,
		};
		let own = self.own.clone();
		let session = Session::open(command, start, move |live| {
			own.send(Note::Live(generation, Box::new(live))).is_ok()
		});
		self.stage = Stage::Awake(Up {
			session,
			_server: server,
			_wall: wall,
			shape,
			live: None,
			given: 0,
			card: None,
			tokens: 0,
			quota: None,
			over: None,
		});
		self.give();
		self.rest();
	}

	/// Gives the turn to the session, once there is one that can take it.
	fn give(&mut self) {
		let (Stage::Awake(up), Some(task)) = (&self.stage, &self.task) else {
			return;
		};
		if task.given || up.over.is_some() {
			return;
		}
		let Some(scene) = self.scene() else {
			return;
		};
		let (Stage::Awake(up), Some(task)) = (&mut self.stage, &mut self.task) else {
			return;
		};
		task.given = true;
		task.hands.kind = up.shape.kind;
		let other = match task.turn.why {
			Why::Bot(other) | Why::Answer(other) => {
				let name = task
					.hands
					.voice
					.look(move |state, _| state.data.world.bot(other).map(|bot| bot.name.clone()));
				name.flatten()
			}
			_ => None,
		};
		let header = scene::header(
			&task.turn.why,
			task.turn.job,
			other.as_deref(),
			SystemTime::now(),
		);
		let handed = hand(&task.turn.text, |brought| {
			found(&task.hands, &task.turn, brought)
		});
		let card = (up.card.as_ref() != Some(&scene.card)).then_some(&*scene.card);
		let before = (up.given == 0).then_some(&*scene.before);
		let text = scene::message(card, before, &header, &handed.text);
		let attachments = handed.files.iter();
		let attachments =
			attachments.filter_map(|path| Attachment::read(path, &self.nest.folder).ok());
		up.session.say(Told {
			written: text.as_str().into(),
			attachments: attachments.collect(),
			..Told::default()
		});
		up.given += 1;
		up.card = Some(scene.card);
	}

	fn hear(&mut self, live: Box<Live>) {
		let Stage::Awake(up) = &mut self.stage else {
			return;
		};
		let agent = up.shape.role.agent;
		let tokens = live.spent.tokens.saturating_sub(up.tokens);
		up.tokens += tokens;
		let quota = live.quota.filter(|quota| up.quota != Some(*quota));
		let quota = quota.map(|quota| quota.since(up.quota.replace(quota).unwrap_or_default()));
		self.go_on_with(live);
		// What it has just ended is not stopped by what it cost.
		if (tokens > 0 || quota.is_some())
			&& let Some(voice) = &self.voice
		{
			voice.spent(agent, tokens, quota);
		}
	}

	fn go_on_with(&mut self, live: Box<Live>) {
		let Stage::Awake(up) = &mut self.stage else {
			return;
		};
		up.live = Some(live);
		let quiet = up.is_quiet();
		let live = up.live.as_ref().expect("it was just put there");
		let gone = match &live.now {
			Now::Gone { trouble } => Some(trouble.clone()),
			_ => None,
		};
		let Some(task) = self
			.task
			.as_mut()
			.filter(|task| task.given && up.over.is_none())
		else {
			// Nobody is waiting for it, and the next turn starts another.
			if up.is_broken() {
				self.sleep();
				self.wake_for_task();
			}
			return;
		};
		task.hear(live, up.shape.role.agent, up.given);
		if let Some(trouble) = gone {
			let trouble = trouble.unwrap_or(Trouble::Died {
				said: String::new(),
			});
			self.has_trouble(&trouble);
			return;
		}
		if !quiet {
			return;
		}
		match &live.now {
			Now::Idle {
				trouble: Some(trouble),
			} => {
				let trouble = trouble.clone();
				self.has_trouble(&trouble);
			}
			// What it is still doing was asked for before it ended.
			_ if !task.calls.is_empty() || task.running > 0 => {}
			_ => self.end_task(None),
		}
	}

	/// The session ended while its last turn was being stopped, and there may be another one waiting.
	fn wake_for_task(&mut self) {
		if self.task.is_some() {
			self.wake();
		}
	}

	fn has_trouble(&mut self, trouble: &Trouble) {
		let Stage::Awake(up) = &self.stage else {
			return;
		};
		let (agent, model) = (up.shape.role.agent, up.shape.role.model.is_some());
		let Some(task) = &mut self.task else {
			return;
		};
		let fresh = task.hands.is_fresh();
		// A session that is broken is not the bot's fault: another one knows all that was said.
		let again = match trouble {
			Trouble::Full | Trouble::Forgot | Trouble::Died { .. } | Trouble::NotStarted { .. } => {
				fresh
			}
			Trouble::NotAvailable { .. } if model => {
				if let Some(role) = task.left.front_mut() {
					role.model = None;
				}
				fresh
			}
			_ => false,
		};
		if again && !mem::replace(&mut task.tried_again, true) {
			task.given = false;
			task.told.clear();
			task.webs = 0;
			self.sleep();
			self.wake();
			return;
		}
		self.sleep();
		self.went_wrong(Stop {
			why: snag(agent, trouble),
			detail: format!("{trouble:?}"),
		});
	}

	/// It can't go on with this agent. If there is another one to think for it, it does.
	fn went_wrong(&mut self, stop: Stop) {
		let Some(task) = &mut self.task else {
			return;
		};
		let own = (task.left.front()).is_none_or(|role| Some(role.agent) == task.chosen);
		// One that the person chose and is broken is told, and not hidden behind the other one.
		let goes_on = match own {
			true => matches!(stop.why, Snag::SignedOut { .. } | Snag::Missing { .. }),
			false => never_began(&stop.why),
		};
		let fresh = task.hands.is_fresh();
		let stop = match (task.stop.take().filter(|_| fresh), own) {
			(None, _) => stop,
			(Some(other), true) => to_tell(stop, other),
			(Some(chosen), false) => to_tell(chosen, stop),
		};
		if goes_on && fresh && task.left.len() > 1 {
			task.stop = Some(stop);
			task.left.pop_front();
			task.given = false;
			task.told.clear();
			self.wake();
			return;
		}
		self.end_task(Some(stop));
	}

	/// Ends the turn for the engine, and has the agent rest before the next one.
	fn end_task(&mut self, stop: Option<Stop>) {
		let Some(task) = &self.task else {
			return;
		};
		task.hands.voice.tell(match stop {
			None => Heard::Done,
			Some(Stop { why, detail }) => Heard::Stuck { why, detail },
		});
		self.leave_task();
		self.rest();
	}

	fn leave_task(&mut self) {
		let Some(task) = self.task.take() else {
			return;
		};
		task.hands.over.store(true, Ordering::Relaxed);
		for (_, call) in task.calls {
			reply(call, Reply::failed(act::TOO_LATE));
		}
		if let Stage::Awake(up) = &mut self.stage
			&& task.given
			&& !up.is_quiet()
			&& up.over.is_none()
		{
			up.over = Some((Instant::now(), false));
		}
	}

	/// Uses the tools it asked for. The ones that only look at projects go at once, and the others one
	/// after another, when what was asked before them has ended.
	fn use_tools(&mut self, now: Instant) {
		let Some(task) = &mut self.task else {
			return;
		};
		while let Some((at, call)) = task.calls.front() {
			if now < *at + task.holds(call, &self.times) {
				return;
			}
			let alone = act::is_alone(call.tool);
			let slow = alone || act::is_slow(call.tool);
			if (alone || !slow) && task.running > 0 {
				return;
			}
			let Some((_, call)) = task.calls.pop_front() else {
				return;
			};
			if !call.answer.is_wanted() {
				continue;
			}
			task.said = false;
			if slow {
				task.running += 1;
				let (hands, own, generation) =
					(task.hands.clone(), self.own.clone(), self.generation);
				let acts = thread::spawn(move || {
					let done = act::act(&hands, call.tool, call.input);
					// What comes after it may begin before its answer is read.
					own.send(Note::Answered(generation)).ok();
					call.answer.say(&done.reply);
				});
				self.ending.retain(|ending| !ending.is_finished());
				self.ending.push(acts);
				continue;
			}
			let done = act::act(&task.hands, call.tool, call.input);
			thread::spawn(move || call.answer.say(&done.reply));
			if done.ends {
				self.end_task(None);
				return;
			}
		}
	}

	fn rest(&mut self) {
		if self.task.is_none() && !self.watched {
			self.unseen.get_or_insert_with(Instant::now);
		}
		if self.task.is_none() && !self.watched && !matches!(self.stage, Stage::Asleep) {
			self.rests = Some(Instant::now());
			self.idle.add(self.key, self.own.clone());
		}
	}

	/// Lets go of its session. Ending what is in a box takes a moment, which nobody waits for.
	fn sleep(&mut self) {
		self.generation += 1;
		self.rests = None;
		if let Stage::Awake(up) = mem::take(&mut self.stage) {
			self.let_go(up);
		}
	}

	fn let_go(&mut self, what: impl Send + 'static) {
		self.ending.retain(|ending| !ending.is_finished());
		self.ending.push(thread::spawn(move || drop(what)));
	}
}

impl Task {
	/// How long a tool waits for what was said before it. What goes under those words is nothing without
	/// them, so it waits more.
	fn holds(&self, call: &Call, times: &Times) -> Duration {
		if act::goes_under_words(call.tool) && !self.said {
			times.holds * 10
		} else {
			times.holds
		}
	}

	/// Tells what is new in what the session has said since it was given the turn.
	fn hear(&mut self, live: &Live, agent: Agent, given: usize) {
		let voice = &self.hands.voice;
		if self.told.is_empty() {
			let name = live.conversation.model.clone();
			voice.tell(Heard::Model { agent, name });
		}
		let mut messages = 0;
		let entries = live.conversation.entries.iter().skip_while(|entry| {
			messages += usize::from(matches!(***entry, Entry::Person { .. }));
			messages < given
		});
		let (mut said, mut webs) = (0, 0);
		for entry in entries {
			match &**entry {
				Entry::Agent { .. } | Entry::Called(_) => {
					let text = entry.said().unwrap_or_default();
					if self.told.len() == said {
						self.told.push(0);
					}
					let told = &mut self.told[said];
					if let Some(new) = text.get(*told..).filter(|new| !new.is_empty()) {
						let gap = if *told == 0 && said > 0 { "\n\n" } else { "" };
						*told = text.len();
						self.hands.spoke.store(true, Ordering::Relaxed);
						self.said = true;
						voice.tell(Heard::Text(format!("{gap}{new}")));
					}
					said += 1;
				}
				Entry::Work(work) => {
					for step in &work.steps {
						let Step::Web { what, seconds } = step else {
							continue;
						};
						webs += 1;
						if webs > self.webs {
							self.webs = webs;
							voice.tell(Heard::Did {
								text: what.clone(),
								seconds: *seconds,
								command: None,
								good: true,
							});
						}
					}
				}
				_ => {}
			}
		}
		if let Now::Working {
			doing: Doing::Browsing { what },
			..
		} = &live.now
			&& self.doing != *what
		{
			self.doing = what.clone();
			voice.tell(Heard::Doing(what.clone()));
		}
	}
}

/// What the person brought, as it is now. It goes through the same as what the bot reads itself.
fn found(hands: &Hands, turn: &Turn, brought: &Brought) -> Found {
	use super::look::hide;
	let path = match brought {
		Brought::File { path } | Brought::Lines { path, .. } | Brought::Name { path, .. } => path,
		_ => {
			return match turn.source.find(brought) {
				Found::Text(text) => Found::Text(hide(&text)),
				// It can't open what is pasted, so the text of it goes in.
				Found::Apart(path) => match start_of(&path) {
					Some(text) => Found::Text(hide(&text)),
					None => Found::Apart(path),
				},
				found => found,
			};
		}
	};
	let folder = turn.source.folder.clone();
	let ground = hands.voice.look(move |state, _| {
		let mut projects = state.data.world.projects.iter();
		let project = projects.find(|project| project.path == folder)?;
		Some((project.id, state.harness(project.id).ok()?, folder))
	});
	let Some((project, harness, folder)) = ground.flatten() else {
		return Found::Gone;
	};
	let ground = Ground {
		project,
		folder,
		harness,
		data: hands.nest.data.clone(),
	};
	let may = matches!(
		hands.voice.could(Power::Read { project }),
		Verdict::Yes | Verdict::YesOnce
	);
	if !may || ground.closed(path).is_some() {
		return Found::Gone;
	}
	match turn.source.find(brought) {
		Found::Text(text) => Found::Text(hide(&text)),
		found => found,
	}
}

/// What the person has to know when neither of the two agents could: what stopped the one they chose,
/// unless the other one is nearer to work.
fn to_tell(chosen: Stop, other: Stop) -> Stop {
	let is_missing = |stop: &Stop| matches!(stop.why, Snag::Missing { .. });
	match !never_began(&other.why) || is_missing(&chosen) && !is_missing(&other) {
		true => other,
		false => chosen,
	}
}

/// It stopped before it could be known whether somebody is signed in to it, or because nobody is.
fn never_began(why: &Snag) -> bool {
	matches!(
		why,
		Snag::SignedOut { .. }
			| Snag::Missing { .. }
			| Snag::NotReady { .. }
			| Snag::Stopped {
				trouble: Trouble::NotStarted { .. } | Trouble::Died { .. },
				..
			}
	)
}

fn snag(agent: Agent, trouble: &Trouble) -> Snag {
	match trouble {
		Trouble::SignedOut => Snag::SignedOut { agent },
		Trouble::NoQuota { resets_at } => Snag::NoQuota {
			agent,
			renews_at: resets_at
				.and_then(|at| u64::try_from(at).ok())
				.map(|at| SystemTime::UNIX_EPOCH + Duration::from_secs(at))
				// One that is over says nothing of when to go on.
				.filter(|at| *at > SystemTime::now()),
			used_up: true,
		},
		Trouble::Offline => Snag::Offline { agent },
		Trouble::Busy => Snag::Busy { agent },
		_ => Snag::Stopped {
			agent,
			trouble: trouble.clone(),
		},
	}
}

/// The text of a file, if it is one, and as much of it as a message takes.
fn start_of(path: &Path) -> Option<String> {
	let mut bytes = Vec::new();
	let file = File::open(path).ok()?;
	file.take(MOST_OF_ONE as u64 - 100)
		.read_to_end(&mut bytes)
		.ok()?;
	let end = match std::str::from_utf8(&bytes) {
		Ok(_) => bytes.len(),
		// It was cut in the middle of a letter.
		Err(error) if error.error_len().is_none() => error.valid_up_to(),
		Err(_) => return None,
	};
	if bytes.contains(&0) {
		return None;
	}
	bytes.truncate(end);
	String::from_utf8(bytes).ok()
}

/// What the person wrote, without what is in the things they brought.
pub(super) fn own_words(written: &Written) -> String {
	let texts = written.parts().iter().filter_map(|part| match part {
		Part::Text(text) => Some(text.as_str()),
		Part::Brought(_) => None,
	});
	texts.collect()
}

/// The one who asked may be slow to hear it, and nobody here waits for that.
fn reply(call: Call, reply: Reply) {
	thread::spawn(move || call.answer.say(&reply));
}
