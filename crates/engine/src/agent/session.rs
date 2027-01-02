use std::{
	collections::{BTreeMap, VecDeque},
	mem,
	path::PathBuf,
	process::Command,
	sync::{
		Arc,
		mpsc::{Receiver, RecvTimeoutError, Sender, channel},
	},
	thread,
	time::{Duration, Instant, SystemTime},
};

use agent_client_protocol_schema::v1::{ContentBlock, SessionUpdate, TextContent};
use serde_json::{Value, json};

use super::{
	Attachment, Quota, Trouble,
	ask::{Asked, What},
	codex,
	hosts::{Host, Known, LONGEST_WHY, Waits, Wish, cancelled},
	judge::{Action, Ruling, Wanted},
	link::{Failure, Heard, Link},
	live::{Ask, AskKind, Choice, Doing, Live, Mode, Model, Now, Spent, Start, Told, Unsent},
	settings::{self, Change, Settings, claude_meta},
	story::Story,
	trouble::NOT_FOUND,
};
use crate::{
	Agent, Called, Duty, Effort, Entry, LineId, Preview, Question, QuestionId, Reaching,
	limits::Hit, others::words, tools,
};

/// An agent at work in a folder, in a thread of its own. Dropping it stops the agent, and nothing
/// else is told.
///
/// Nothing here waits: each order is taken when its turn comes, and what it makes is told as any
/// other change.
#[derive(Debug)]
pub struct Session {
	orders: Sender<Event>,
}

impl Session {
	/// Runs `command`, which is [`Adapter::command`](super::Adapter::command) or the box around it.
	///
	/// `tell` gets a whole picture each time something changes, thirty times per second at most,
	/// and says whether there is still somebody to tell. It runs in the thread of the session.
	pub fn open(
		command: Command,
		start: Start,
		tell: impl FnMut(Live) -> bool + Send + 'static,
	) -> Self {
		Self::with(command, start, Limits::default(), tell)
	}

	pub(super) fn with(
		command: Command,
		start: Start,
		limits: Limits,
		tell: impl FnMut(Live) -> bool + Send + 'static,
	) -> Self {
		let (orders, events) = channel();
		let heard = orders.clone();
		thread::spawn(move || Worker::new(command, start, limits, heard, tell).run(&events));
		Self { orders }
	}

	/// What the person writes. While the agent works it gets it without stopping. With a question
	/// open, it is the answer to it in the person's own words.
	pub fn say(&self, told: Told) {
		self.order(Event::Say(told));
	}

	/// What Astreo tells it, which is not in the conversation.
	pub fn note(&self, text: String) {
		self.order(Event::Note(text));
	}

	/// Shows in the conversation something that is not of this agent.
	pub fn shows(&self, entry: Entry) {
		self.order(Event::Shows(entry));
	}

	/// Shows in the conversation that something was remembered from it.
	pub fn remembers(&self, line: LineId, text: String) {
		self.order(Event::Remembers(line, text));
	}

	/// Shows what the last turn left to see. `before` is how many entries there were then.
	pub fn leaves(&self, name: String, previews: Vec<Preview>, paths: Vec<String>, before: usize) {
		self.order(Event::Leaves(name, previews, paths, before));
	}

	/// With the texts of the options that were chosen, or something else. With nothing, the
	/// question is left without an answer and the agent goes on by itself.
	pub fn answer(&self, question: QuestionId, answers: Vec<String>) {
		self.order(Event::Answer(question, answers));
	}

	/// The agent asks to get into one more host. It is told once the person answers, or at once when
	/// it is known already.
	pub(crate) fn reach(&self, wish: Wish) {
		self.order(Event::Reach(wish));
	}

	/// Stops what it is doing. Asking again while it stops does not wait for it any longer.
	pub fn stop(&self) {
		self.order(Event::Stop);
	}

	/// The id of one of [`Live::models`].
	pub fn set_model(&self, model: Arc<str>) {
		self.order(Event::Model(model));
	}

	/// What it is told from now on is this kind of work, for this model and effort. Without one, it goes
	/// on with the one it has.
	pub fn serve(&self, duty: Duty, model: Option<Arc<str>>, effort: Option<Effort>) {
		self.order(Event::Serve(duty, model, effort));
	}

	pub fn set_mode(&self, mode: Mode) {
		self.order(Event::Mode(mode));
	}

	/// Goes on after a [`Trouble`], from where it was.
	pub fn retry(&self) {
		self.order(Event::Retry);
	}

	/// What its judge answers is not the same any more. What each thing asks is asked again by itself,
	/// and this is for what an agent is only told when it starts.
	pub fn rules_changed(&self) {
		self.order(Event::Rules);
	}

	/// Cuts what it is doing and sends nothing else until [`go_on`](Self::go_on). A question that is
	/// open stays, and what is said meanwhile waits.
	pub fn hold(&self) {
		self.order(Event::Hold);
	}

	/// Goes on from where [`hold`](Self::hold), or the end of the plan, cut it.
	pub fn go_on(&self) {
		self.order(Event::GoOn);
	}

	fn order(&self, event: Event) {
		// Without a thread, the engine is closing.
		_ = self.orders.send(event);
	}
}

impl Drop for Session {
	fn drop(&mut self) {
		self.order(Event::Close);
	}
}

#[derive(Debug)]
enum Event {
	Say(Told),
	Note(String),
	Shows(Entry),
	Leaves(String, Vec<Preview>, Vec<String>, usize),
	Remembers(LineId, String),
	Answer(QuestionId, Vec<String>),
	Reach(Wish),
	Stop,
	Model(Arc<str>),
	Serve(Duty, Option<Arc<str>>, Option<Effort>),
	Mode(Mode),
	Retry,
	Rules,
	Hold,
	GoOn,
	Close,
	/// From the program that was started the given time: another can have taken its place.
	Heard(u32, Heard),
}

#[derive(Clone, Debug, Default)]
struct Message {
	text: String,
	attachments: Vec<Attachment>,
	/// What the person said with it. Without it, it is of Astreo, and the person is not shown it.
	from: Option<Unsent>,
	/// Who answers it, if it is not the agent itself.
	voice: Option<Called>,
}

impl Message {
	fn note(text: String) -> Self {
		Self {
			text,
			..Self::default()
		}
	}

	fn answer(question: QuestionId, said: String, text: String) -> Self {
		Self {
			text,
			from: Some(Unsent::Answer(question, said)),
			..Self::default()
		}
	}
}

/// How long each thing can take.
#[derive(Clone)]
pub(super) struct Limits {
	pub start: Duration,
	/// To change something in the session.
	pub change: Duration,
	pub stop: Duration,
	/// Without hearing anything, when it works without having been told to.
	pub quiet: Duration,
	/// The same, in the middle of a command.
	pub quiet_in_call: Duration,
	/// To end by itself when it is closed.
	pub close: Duration,
	/// For the person to answer a tool, which its agent does not wait for much longer.
	pub answer: Duration,
}

impl Default for Limits {
	fn default() -> Self {
		Self {
			start: Duration::from_secs(90),
			change: Duration::from_secs(30),
			stop: Duration::from_secs(10),
			quiet: Duration::from_secs(3),
			quiet_in_call: Duration::from_secs(120),
			close: Duration::from_secs(2),
			answer: Duration::from_secs(50 * 60),
		}
	}
}

const PICTURE: Duration = Duration::from_millis(33);
const TICK: Duration = Duration::from_secs(1);

enum Phase {
	Starting {
		until: Instant,
	},
	Idle {
		trouble: Option<Trouble>,
	},
	/// Without a prompt, it is something it does by itself, such as going on when a command it
	/// left running ends.
	Working {
		prompted: bool,
		heard: Instant,
	},
	Stopping {
		until: Instant,
	},
	Gone {
		trouble: Option<Trouble>,
	},
}

/// What is expected from the agent.
enum Expected {
	Hello,
	New,
	/// The session of another day. `again`: what was said comes with it.
	Old {
		again: bool,
	},
	Change {
		change: Change,
		until: Instant,
	},
	End,
	Steer(Vec<Message>),
	Quota,
}

struct Worker<T> {
	command: Command,
	start: Start,
	limits: Limits,
	tell: T,
	events: Sender<Event>,
	life: u32,
	/// Whether it was started to look for things in the web. Nothing when it asks each time.
	searches: Option<bool>,
	link: Option<Link>,
	/// When to take the program for lost, once it ended.
	ending: Option<Instant>,
	phase: Phase,
	rested: Option<SystemTime>,
	/// By the number of the message, so in the order they were sent.
	expected: BTreeMap<i64, Expected>,
	/// There is a session to talk to.
	ready: bool,
	/// Something was said in this session, so there is something to come back to.
	spoken: bool,
	can_steer: bool,
	can_tell_quota: bool,
	/// This turn does not take more messages.
	closed: bool,
	settings: Settings,
	changes: VecDeque<Change>,
	models: Arc<[Model]>,
	story: Story,
	tokens: u64,
	asks: VecDeque<Asked>,
	queue: VecDeque<Message>,
	/// What it did without asking before it planned, which is what a yes to the plan gives back.
	before_plan: Mode,
	/// The queue waits until the person says something else.
	held: bool,
	/// Nothing is sent, whatever the person says.
	on_hold: bool,
	/// There is a turn to go on with, before anything else.
	unfinished: bool,
	quota: Option<Quota>,
	/// The last message that was sent, and whether anything came back.
	last: Vec<Message>,
	progress: bool,
	greeting: Option<Trouble>,
	dirty: bool,
	told: Option<Instant>,
	ticked: Instant,
}

impl<T: FnMut(Live) -> bool> Worker<T> {
	fn new(
		command: Command,
		mut start: Start,
		limits: Limits,
		events: Sender<Event>,
		tell: T,
	) -> Self {
		start.mode = allowed(start.mode, start.boxed);
		let story = Story::new(&start.folder, start.conversation.clone());
		Self {
			command,
			limits,
			tell,
			events,
			life: 0,
			searches: None,
			link: None,
			ending: None,
			phase: Phase::Gone { trouble: None },
			rested: None,
			expected: BTreeMap::new(),
			ready: false,
			spoken: start.session.is_some(),
			can_steer: false,
			can_tell_quota: false,
			closed: false,
			settings: Settings::default(),
			changes: VecDeque::new(),
			models: Arc::default(),
			story,
			tokens: 0,
			asks: VecDeque::new(),
			queue: VecDeque::new(),
			before_plan: allowed(Mode::default(), start.boxed),
			held: false,
			on_hold: false,
			unfinished: start.unfinished && start.session.is_some(),
			quota: None,
			last: Vec::new(),
			progress: false,
			greeting: None,
			dirty: true,
			told: None,
			ticked: Instant::now(),
			start,
		}
	}

	fn run(mut self, events: &Receiver<Event>) {
		self.begin();
		for (question, said) in mem::take(&mut self.start.answered) {
			self.answer_late(question, &said);
		}
		for told in mem::take(&mut self.start.said) {
			self.say(told);
		}
		loop {
			if !self.publish() {
				break;
			}
			let wait = self.next().saturating_duration_since(Instant::now());
			match events.recv_timeout(wait) {
				Ok(Event::Close) | Err(RecvTimeoutError::Disconnected) => break,
				Ok(event) => self.take(event),
				Err(RecvTimeoutError::Timeout) => {}
			}
			self.on_time();
			self.advance();
		}
		if matches!(self.phase, Phase::Working { .. }) {
			self.cancel();
		}
		self.withdraw_all();
		if let Some(link) = self.link.take() {
			link.close(self.limits.close);
		}
	}

	fn take(&mut self, event: Event) {
		match event {
			Event::Say(told) => self.say(told),
			Event::Note(text) => self.send(Message::note(text)),
			Event::Shows(entry) => self.story.shows(entry),
			Event::Remembers(line, text) => self.story.remembers(line, text),
			Event::Leaves(name, previews, paths, before) => {
				self.story.leaves(name, previews, paths, before);
			}
			Event::Answer(question, answers) => self.answer(question, answers),
			Event::Reach(wish) => self.hear_wish(wish),
			Event::Stop => self.stop(),
			Event::Model(model) => self.change_model(model),
			Event::Serve(duty, model, effort) => {
				self.start.duty = duty;
				if let Some(model) = model {
					self.change_model(model);
				}
				// After the model, because each one has its own.
				self.changes.extend(effort.map(Change::effort));
				self.start.effort = effort.or(self.start.effort);
			}
			Event::Mode(mode) => {
				self.take_mode(allowed(mode, self.start.boxed));
				self.change_mode();
			}
			Event::Retry => self.retry(),
			Event::Rules => self.follow_rules(),
			Event::Hold => self.on_hold = true,
			Event::GoOn => self.go_on(),
			// Of one that was let go there is nothing to hear, and its end says nothing new.
			Event::Heard(life, heard) if life == self.life && self.link.is_some() => {
				self.hear(heard)
			}
			Event::Heard(..) | Event::Close => return,
		}
		self.dirty = true;
	}

	// Starting.

	fn begin(&mut self) {
		self.life += 1;
		self.dirty = true;
		self.ending = None;
		self.ready = false;
		self.closed = false;
		self.greeting = None;
		self.searches = self.may_search();
		if let Some(searches) = self.searches {
			codex::guard(&mut self.command, &self.start, searches);
		}
		let (events, life) = (self.events.clone(), self.life);
		let hear = move |heard| events.send(Event::Heard(life, heard)).is_ok();
		match Link::open(&mut self.command, hear) {
			Ok(mut link) => {
				self.phase = Phase::Starting {
					until: Instant::now() + self.limits.start,
				};
				let id = link.ask("initialize", &hello(self.start.bare));
				self.expected.insert(id, Expected::Hello);
				self.link = Some(link);
			}
			Err(error) => self.lose(Some(Trouble::NotStarted {
				said: error.to_string(),
			})),
		}
	}

	/// Codex never asks before it searches: it is told when it starts whether it can.
	fn may_search(&self) -> Option<bool> {
		let told = self.start.agent == Agent::Codex && self.start.judge.is_some();
		told.then(|| self.lets_search())
	}

	fn lets_search(&self) -> bool {
		let search = Action::Search(String::new());
		let judge = self.start.judge.as_ref();
		judge.is_some_and(|judge| judge.about(&search, self.start.mode) == Ruling::Go)
	}

	/// In the middle of something, it starts again with what holds now and goes on from where it was.
	/// While it rests, it does with the next message.
	fn follow_rules(&mut self) {
		if self.may_search() == self.searches {
			return;
		}
		match self.phase {
			Phase::Starting { .. } => self.start_again(),
			// What is being cut goes on later, and by then it is known what holds.
			Phase::Working { .. } if !self.on_hold => {
				self.unfinished |= self.progress;
				self.start_again();
			}
			_ => {}
		}
	}

	fn start_again(&mut self) {
		let held = self.held;
		self.lose(None);
		self.held = held;
		self.begin();
	}

	fn hear_hello(&mut self, answer: &Value) {
		if answer["protocolVersion"] != 1 {
			let said = format!("protocol {}", answer["protocolVersion"]);
			return self.lose(Some(Trouble::NotStarted { said }));
		}
		self.can_steer = answer["_meta"]["steering"]["supported"] == true;
		let can = &answer["agentCapabilities"];
		self.can_tell_quota = can["quota"].is_object();
		let resumes = can["sessionCapabilities"]["resume"].is_object();
		let loads = can["loadSession"] == true;
		// Only the whole session brings what was said, for who does not have it.
		let again = self.story.is_empty();
		let way = match () {
			() if loads && (again || !resumes) => "session/load",
			() if resumes => "session/resume",
			() => "session/new",
		};
		let Some(session) = self.start.session.clone() else {
			return self.open_new();
		};
		if way == "session/new" {
			return self.forget();
		}
		self.story.remember(again);
		let params = self.place(Some(&session));
		self.ask(way, &params, Expected::Old { again });
	}

	fn open_new(&mut self) {
		let params = self.place(None);
		self.ask("session/new", &params, Expected::New);
	}

	/// The agent does not have the session any more.
	fn forget(&mut self) {
		self.greeting = Some(Trouble::Forgot);
		self.start.session = None;
		self.spoken = false;
		self.progress = false;
		self.unfinished = false;
		// The person decides what to say to somebody who remembers nothing.
		self.held = true;
		self.open_new();
	}

	fn path(&self) -> Option<&str> {
		let mut variables = self.command.get_envs();
		let (_, path) = variables.find(|(name, _)| *name == "PATH")?;
		path?.to_str()
	}

	fn place(&self, session: Option<&str>) -> Value {
		let mut params = json!({ "cwd": self.start.folder, "mcpServers": [] });
		if let Some(session) = session {
			params["sessionId"] = session.into();
		}
		if self.start.agent != Agent::Codex
			&& let Some(meta) = claude_meta(
				self.start.boxed,
				self.start.judge.is_some(),
				self.start.strange,
				self.path(),
			) {
			params["_meta"] = meta.into();
		}
		if let Some(text) = &self.start.instructions {
			params["systemPrompt"] = json!({
				"mode": "append",
				"content": [{ "type": "text", "text": text }],
			});
		}
		if let Some(door) = &self.start.tools {
			match self.start.agent {
				Agent::Codex => codex::give_tools(&mut params, door),
				_ => settings::give_tools(&mut params, door),
			}
		}
		if self.start.bare {
			match self.start.agent {
				Agent::Codex => codex::strip(&mut params),
				_ => settings::strip(&mut params, self.lets_search()),
			}
		}
		params
	}

	fn hear_session(&mut self, answer: &Value) {
		if let Some(session) = answer["sessionId"].as_str() {
			self.start.session = Some(session.into());
		}
		self.ready = true;
		if let Some(settings) = Settings::read(&answer["configOptions"]) {
			self.settings = settings;
		}
		self.changes.clear();
		if let Some(model) = &self.start.model {
			self.changes.push_back(Change::model(model));
		}
		// After the model, because each one has its own.
		self.changes.extend(self.start.effort.map(Change::effort));
		self.change_mode();
		self.learn_settings();
		if self.can_tell_quota {
			self.ask("quota/status", &json!({}), Expected::Quota);
		}
	}

	fn hear_quota(&mut self, answer: &Value) {
		if let Some(quota) = Quota::read(answer, SystemTime::now()) {
			self.quota.get_or_insert_default().hear(quota);
			self.dirty = true;
		}
	}

	// What the person does.

	fn say(&mut self, told: Told) {
		let files = told.attachments.iter().map(|it| it.path().to_owned());
		let files: Vec<PathBuf> = files.collect();
		let handed = told.source.hand(&told.written);
		let mut message = Message {
			text: handed.text,
			attachments: told.attachments,
			from: Some(Unsent::Said(told.written.clone())),
			voice: told.voice,
		};
		for file in handed.files {
			match Attachment::read(&file, &self.start.folder) {
				Ok(attachment) => message.attachments.push(attachment),
				Err(_) => {
					let name = file.file_name().unwrap_or_default().to_string_lossy();
					message.text += &format!("\n\n({name} could not be sent with this message.)");
				}
			}
		}
		if message.text.trim().is_empty() && message.attachments.is_empty() {
			return;
		}
		if let Some(question) = self.open_question() {
			let permission = self.asks.front().is_some_and(|ask| {
				ask.question == Some(question) && ask.is_permission() && !ask.is_plan()
			});
			match permission {
				// Saying something else is not a yes nor a no.
				true => {}
				// What goes with it has no place in an answer.
				false
					if message.attachments.is_empty()
						&& !told.written.has_brought()
						&& told.aside.is_none() =>
				{
					return self.answer(question, vec![message.text]);
				}
				false => self.answer(question, Vec::new()),
			}
		}
		if let Some(aside) = told.aside {
			message.text += &format!("\n\n{aside}");
		}
		self.story.person(told.written, files);
		self.send(message);
	}

	fn send(&mut self, message: Message) {
		if message.from.is_some() {
			self.story.forgive();
		}
		self.queue.push_back(message);
		self.held = false;
		if matches!(self.phase, Phase::Gone { .. }) {
			self.begin();
		}
	}

	fn answer(&mut self, question: QuestionId, answers: Vec<String>) {
		let said = answers.join(", ");
		if self
			.asks
			.front()
			.is_none_or(|ask| ask.question != Some(question))
		{
			if self
				.question(question)
				.is_some_and(|asked| asked.answer.is_none())
			{
				self.answer_late(question, &said);
			}
			return;
		}
		let Some(mut ask) = self.asks.pop_front() else {
			return;
		};
		if let What::Host(host) = ask.what {
			return self.decide_host(question, host, &answers);
		}
		if self.on_hold && !ask.is_permission() {
			// The turn is cut with the answer, which could get lost with it: it goes in the next.
			if let Some(link) = &self.link {
				link.reply(&ask.request, &ask.nobody());
			}
			self.answer_late(question, &said);
			return self.show_ask();
		}
		let answered = ask.answer(&answers);
		self.story.answer(question, said.clone());
		match answered.reply {
			None => {
				ask.question = None;
				self.asks.push_front(ask);
			}
			Some(reply) => {
				if ask.is_plan() {
					self.decide_plan(answered.yes);
				} else if let What::Permission(permission) = &ask.what
					&& !answered.yes
				{
					self.story.refuse(permission.call.tool_call_id.to_string());
					self.closed |= ends_turn(&reply);
				}
				if let Some(link) = &self.link {
					link.reply(&ask.request, &reply);
				}
			}
		}
		self.show_ask();
		if let Some(text) = answered.say {
			self.send(Message::answer(question, said, text));
		}
	}

	/// A question from another day: nobody waits for it, but the agent remembers what it asked.
	fn answer_late(&mut self, question: QuestionId, said: &str) {
		let Some(asked) = self.question(question) else {
			return;
		};
		// Nothing opens for who does not wait any more: it asks again if it still wants it.
		if asked.reaching.is_some() {
			return self.story.answer(question, String::new());
		}
		let text = format!("{}\n\n{said}", asked.text);
		self.story.answer(question, said.to_owned());
		if !said.is_empty() {
			self.send(Message::answer(question, said.to_owned(), text));
		}
	}

	fn decide_plan(&mut self, yes: bool) {
		if !yes {
			// The turn ends with the no, and what is said next is for another.
			self.closed = true;
			return;
		}
		self.start.mode = self.acts();
		// Claude changes it with the yes. Codex starts at once with what it may do at that moment.
		if self.start.agent == Agent::Codex {
			self.change_mode();
			self.change_next();
		}
	}

	fn stop(&mut self) {
		self.held = true;
		self.unfinished = false;
		match self.phase {
			Phase::Working { prompted, .. } => self.interrupt(prompted),
			Phase::Stopping { .. } => self.lose(None),
			// Something that it left behind its turn can still be asking.
			Phase::Idle { .. } if self.is_asking() => self.withdraw_all(),
			_ => {}
		}
	}

	fn interrupt(&mut self, prompted: bool) {
		self.cancel();
		self.withdraw_all();
		self.story.interrupt();
		if prompted {
			self.phase = Phase::Stopping {
				until: Instant::now() + self.limits.stop,
			};
		} else {
			self.rest(None);
		}
	}

	/// The same as to stop it, but there is something to go on with.
	fn cut(&mut self, prompted: bool) {
		if self.progress {
			self.unfinished = true;
		} else {
			let last = mem::take(&mut self.last);
			self.put_back(last);
		}
		self.interrupt(prompted);
		self.dirty = true;
	}

	fn go_on(&mut self) {
		self.on_hold = false;
		self.held = false;
		self.story.forgive();
		match &mut self.phase {
			Phase::Idle { trouble } => *trouble = None,
			Phase::Gone { .. } if self.unfinished || !self.queue.is_empty() => self.begin(),
			_ => {}
		}
	}

	fn cancel(&self) {
		if let (Some(link), Some(session)) = (&self.link, &self.start.session) {
			link.tell("session/cancel", &json!({ "sessionId": session }));
		}
	}

	fn retry(&mut self) {
		let (Phase::Idle { trouble } | Phase::Gone { trouble }) = &self.phase else {
			return;
		};
		if trouble.is_some() && !self.last.is_empty() {
			if self.progress {
				self.unfinished = true;
			} else {
				self.put_back(self.last.clone());
			}
		}
		self.held = false;
		if matches!(self.phase, Phase::Gone { .. }) {
			self.begin();
		}
	}

	// What the agent says.

	fn hear(&mut self, heard: Heard) {
		match heard {
			Heard::Reply { id, result } => match (self.expected.remove(&id), result) {
				(Some(expected), Ok(answer)) => self.hear_answer(expected, &answer),
				(Some(expected), Err(failure)) => self.hear_failure(expected, &failure),
				(None, _) => {}
			},
			Heard::Request { id, method, params } => self.hear_request(id, &method, params),
			Heard::Note { method, params } => match method.as_str() {
				"session/update" => self.hear_update(params),
				"$/cancel_request" => self.withdraw(&params["requestId"]),
				"quota/status_update" => self.hear_quota(&params),
				_ => {}
			},
			// What it complained about can still be on its way.
			Heard::End => self.ending = Some(Instant::now() + Duration::from_millis(100)),
		}
	}

	fn hear_answer(&mut self, expected: Expected, answer: &Value) {
		match expected {
			Expected::Hello => self.hear_hello(answer),
			Expected::New => self.hear_session(answer),
			Expected::Old { .. } => {
				self.story.remember(false);
				self.hear_session(answer);
			}
			Expected::Change { .. } => {
				if let Some(settings) = Settings::read(&answer["configOptions"]) {
					self.settings = settings;
				}
				self.learn_settings();
			}
			Expected::End => {
				let trouble = match answer["stopReason"].as_str() {
					Some("max_tokens" | "max_turn_requests") => Some(Trouble::CutShort),
					Some("refusal") => Some(Trouble::Refused),
					_ => None,
				};
				self.rest(trouble);
			}
			Expected::Steer(messages) => match answer["outcome"].as_str() {
				Some("injected" | "startedNewTurn") if self.progress => {}
				// It is lost with the turn, if that ends without having begun.
				Some("injected" | "startedNewTurn") if self.is_prompted() => {
					self.last.extend(messages);
				}
				_ => self.not_steered(messages),
			},
			Expected::Quota => self.hear_quota(answer),
		}
	}

	fn hear_failure(&mut self, expected: Expected, failure: &Failure) {
		let mut said = None;
		if matches!(expected, Expected::End) {
			let error = (!codex::fails_without_a_word(failure)).then_some(&*failure.message);
			if let Some((text, alone)) = self.story.take_back(error) {
				self.progress &= !alone;
				said = error.is_none().then_some(text);
			}
		}
		let trouble = || Trouble::from_failure(failure, said.as_deref());
		match expected {
			Expected::Hello | Expected::New => self.lose(Some(match trouble() {
				Trouble::Other { said } | Trouble::Died { said } => Trouble::NotStarted { said },
				trouble => trouble,
			})),
			Expected::Old { .. } => {
				self.story.remember(false);
				if is_not_found(failure) {
					self.forget();
				} else {
					self.lose(Some(trouble()));
				}
			}
			Expected::Change { change, .. } => self.not_changed(change, &trouble()),
			Expected::End if failure.code == CANCELLED => self.rest(None),
			Expected::End => match self.unheard(trouble()) {
				// Who signs in again does it outside, and this program would not know.
				trouble @ (Trouble::SignedOut | Trouble::Died { .. }) => self.lose(Some(trouble)),
				trouble => self.rest(Some(trouble)),
			},
			Expected::Steer(messages) => self.not_steered(messages),
			Expected::Quota => {}
		}
	}

	/// When the turn did not even start, what was said is still to be sent.
	fn unheard(&mut self, trouble: Trouble) -> Trouble {
		if !self.progress && trouble != Trouble::Full {
			let last = mem::take(&mut self.last);
			self.put_back(last);
		}
		trouble
	}

	fn put_back(&mut self, messages: Vec<Message>) {
		for message in messages.into_iter().rev() {
			if message.from.is_none() && message.text == CONTINUE {
				self.unfinished = true;
			} else {
				self.queue.push_front(message);
			}
		}
	}

	/// The turn was ending when the message arrived: it goes at the start of another.
	fn not_steered(&mut self, messages: Vec<Message>) {
		self.put_back(messages);
		match self.phase {
			Phase::Working { prompted: true, .. } => self.closed = true,
			Phase::Working { .. } => self.rest(None),
			_ => {}
		}
	}

	fn hear_update(&mut self, mut params: Value) {
		if params["sessionId"].as_str() != self.start.session.as_deref() {
			return;
		}
		// What is said of something newer than this version of the protocol is not understood.
		let update = params["update"].take();
		match update["sessionUpdate"].as_str() {
			Some("config_option_update") => {
				if let Some(settings) = Settings::read(&update["configOptions"]) {
					self.settings = settings;
					self.learn_settings();
				}
				return;
			}
			Some("current_mode_update") => {
				self.settings
					.set_mode(update["currentModeId"].as_str().unwrap_or_default());
				return self.learn_settings();
			}
			// One for each call to the model, also those of its helpers and of a turn that was stopped.
			Some("token_usage") => {
				let tokens = update["usage"]["totalTokens"].as_u64().unwrap_or_default();
				self.tokens = self.tokens.saturating_add(tokens);
				return;
			}
			_ => {}
		}
		let Ok(update) = serde_json::from_value::<SessionUpdate>(update) else {
			return;
		};
		if self.is_deaf() {
			return;
		}
		let works = self.story.hear(update);
		// What is said is not read until it has made room for it.
		self.progress |= works && self.story.doing() != Doing::Compacting;
		match &mut self.phase {
			Phase::Working { heard, .. } => *heard = Instant::now(),
			Phase::Idle { .. } if works => {
				// The time of this turn starts with what has just arrived.
				self.story.wait(false);
				self.phase = Phase::Working {
					prompted: false,
					heard: Instant::now(),
				};
			}
			_ => {}
		}
	}

	/// It is telling again what is already in the conversation.
	fn is_deaf(&self) -> bool {
		self.expected
			.values()
			.any(|it| matches!(it, Expected::Old { again: false }))
	}

	fn hear_request(&mut self, id: Value, method: &str, params: Value) {
		let Some(link) = &self.link else { return };
		let asked = match method {
			"session/request_permission" => {
				let free = self.acts() == Mode::Free && self.start.judge.is_none();
				Asked::permission(id.clone(), params, free)
			}
			"elicitation/create" => Asked::form(id.clone(), &params),
			_ => return link.refuse(&id, -32601, "Method not found"),
		};
		let Some(mut asked) = asked else {
			return link.refuse(&id, -32602, "Invalid params");
		};
		if self.start.judge.is_some() {
			asked.only_once();
		}
		if matches!(self.phase, Phase::Stopping { .. } | Phase::Gone { .. }) {
			return link.reply(&id, &asked.nobody());
		}
		let mut reaches = None;
		if let What::Permission(permission) = &asked.what {
			self.story.hear_asked((*permission.call).clone());
			let wanted = Wanted {
				agent: self.start.agent,
				folder: &self.start.folder,
				call: &permission.call,
				tool: self.story.tool(&permission.call.tool_call_id.0),
				erases: self.story.erases(&permission.call.tool_call_id.0),
			};
			let ruling = self
				.start
				.judge
				.as_ref()
				.filter(|_| !asked.is_plan())
				.map(
					|judge| match self.start.tools.is_some() && tools::is_own(wanted.tool) {
						// What they do is looked at where it is done, and no other server can have the name.
						true if wanted.tool != tools::RUN => Ruling::Go,
						true => judge.rule(&wanted, self.start.mode),
						false => judge.rule(&wanted, self.start.mode),
					},
				);
			let yes = matches!(ruling, Some(Ruling::Go));
			let reply = permission.reply(yes);
			match (ruling, reply) {
				(Some(Ruling::Go), Some(reply)) => return link.reply(&id, &reply),
				(Some(Ruling::Stop { why }), reply) => {
					self.story.refuse(permission.call.tool_call_id.to_string());
					let reply = reply.unwrap_or_else(|| asked.nobody());
					link.reply(&id, &reply);
					self.closed |= ends_turn(&reply);
					// The answer has no place for a reason, and without it the agent gives up.
					self.queue.push_back(Message::note(why));
					return;
				}
				(Some(Ruling::Ask(limit)), _) => asked.limit = limit,
				(
					Some(Ruling::Reach {
						host,
						address,
						always,
						limit,
					}),
					_,
				) => reaches = Some((host, address, always, limit)),
				_ => {}
			}
		}
		if let Some((rule, address, always, limit)) = reaches
			&& let What::Permission(permission) = asked.what
		{
			let waits = Waits::Call {
				request: id,
				permission: permission.into(),
			};
			let address = words::line(&address, LONGEST_WHY);
			return self.ask_for_host(Host::new(rule, address, always, waits), limit);
		}
		self.asks.push_back(asked);
		self.show_ask();
	}

	// Hosts.

	fn hear_wish(&mut self, wish: Wish) {
		let Wish { host, why, answer } = wish;
		let waits = Waits::Tool {
			answer,
			until: Instant::now() + self.limits.answer,
		};
		let is_there = matches!(self.phase, Phase::Working { .. } | Phase::Idle { .. });
		let known = self.start.hosts.as_ref().filter(|_| is_there);
		// What it was when it was asked for can have changed on the way here.
		let outcome = match known.map(|hosts| hosts.look(&host)) {
			Some(Known::Ask { always, limit }) => {
				return self.ask_for_host(Host::new(host, why, always, waits), limit);
			}
			Some(Known::Open) => Some(Ok(())),
			Some(Known::Against(why)) => Some(Err(why)),
			None => None,
		};
		self.tell_host(Host::new(host, why, false, waits), outcome.as_ref(), false);
	}

	/// The ones that ask for the same are one question.
	fn ask_for_host(&mut self, host: Host, limit: Option<Hit>) {
		let asked = self.asks.iter_mut().find_map(|ask| match &mut ask.what {
			What::Host(asked) if asked.rule == host.rule => Some(asked),
			_ => None,
		});
		match asked {
			Some(asked) => asked.waits.extend(host.waits),
			None => self.asks.push_back(Asked::host(host, limit)),
		}
		self.show_ask();
	}

	fn decide_host(&mut self, question: QuestionId, host: Host, answers: &[String]) {
		let said = answers.join("\n");
		let choice = host.read(&said);
		let outcome = (choice.zip(self.start.hosts.as_ref()))
			.map(|(choice, hosts)| hosts.decide(&host.rule, choice));
		self.story.answer(question, said.clone());
		if let Some(Ok(())) = outcome
			&& let Phase::Idle { .. } = self.phase
		{
			// Its turn ended without waiting for the tool, and nothing else would bring it back.
			let opened = host.reply(outcome.as_ref()).words();
			self.queue.push_back(Message::note(opened));
		}
		// With a no, the person has said all there is to say.
		let is_news = matches!(choice, Some(Choice::Yes | Choice::YesAlways));
		let is_own_words = choice == Some(Choice::No) && said != Reaching::NO;
		self.tell_host(host, outcome.as_ref(), is_news);
		self.show_ask();
		if is_own_words {
			self.send(Message::answer(question, said.clone(), said));
		}
	}

	/// Tells the ones that wait for a host what came of it: nothing when nobody answered. `is_news`:
	/// why it is not open is not what the person said.
	fn tell_host(&mut self, host: Host, outcome: Option<&Result<(), String>>, is_news: bool) {
		let reply = host.reply(outcome);
		for waits in host.waits {
			let (request, permission) = match waits {
				Waits::Tool { answer, .. } => {
					answer.say_apart(reply.clone());
					continue;
				}
				Waits::Call {
					request,
					permission,
				} => (request, permission),
			};
			let opens = matches!(outcome, Some(Ok(())));
			let said = permission.reply(opens).unwrap_or_else(cancelled);
			if let Some(link) = &self.link {
				link.reply(&request, &said);
			}
			if !opens {
				(self.story).refuse(permission.call.tool_call_id.to_string());
				self.closed |= ends_turn(&said);
			}
			if let Some(Err(why)) = outcome
				&& is_news
			{
				self.queue.push_back(Message::note(why.clone()));
			}
		}
	}

	/// Leaves the questions whose agent does not wait any more, which it does not say, or has waited
	/// for too long.
	fn leave_unwanted(&mut self) {
		for ask in &mut self.asks {
			if let What::Host(host) = &mut ask.what {
				host.leave_unwanted();
			}
		}
		let is_left = |ask: &Asked| matches!(&ask.what, What::Host(host) if host.waits.is_empty());
		while let Some(at) = self.asks.iter().position(is_left) {
			self.leave_ask(at);
		}
	}

	// Questions.

	/// One at a time: the next is made when this one is answered.
	fn show_ask(&mut self) {
		let stops = self.asks.iter().any(|ask| ask.stops);
		if let Some(ask) = self.asks.front_mut()
			&& ask.question.is_none()
		{
			let about = match &ask.what {
				What::Permission(permission) => {
					self.story
						.says(permission.plan.as_deref().unwrap_or_default());
					self.story.about_call(&permission.call.fields)
				}
				What::Form(_) | What::Host(_) => None,
			};
			let shown = ask.shown();
			// Where it wants to get into is not a line of the code, whatever its reason says.
			let about = about.or_else(|| match &shown.reaching {
				Some(_) => None,
				None => self.story.about_text(&shown.text),
			});
			ask.question = Some(self.story.ask(shown, about));
		}
		if matches!(self.phase, Phase::Working { .. }) {
			self.story.wait(stops);
		}
	}

	/// The agent does not wait for the answer any more.
	fn withdraw(&mut self, request: &Value) {
		let is_it = |ask: &Asked| match &ask.what {
			What::Host(host) => host.is_of(request),
			What::Permission(_) | What::Form(_) => ask.request == *request,
		};
		let Some(at) = self.asks.iter().position(is_it) else {
			return;
		};
		if let Some(link) = &self.link {
			link.refuse(request, CANCELLED, "Request cancelled");
		}
		if let What::Host(host) = &mut self.asks[at].what {
			host.waits.retain(|wait| !wait.is_of(request));
			if !host.waits.is_empty() {
				return;
			}
		}
		self.leave_ask(at);
	}

	/// Nobody waits for its answer.
	fn leave_ask(&mut self, at: usize) {
		if let Some(question) = self.asks.remove(at).and_then(|ask| ask.question) {
			self.story.answer(question, String::new());
		}
		self.show_ask();
		self.dirty = true;
	}

	fn withdraw_all(&mut self) {
		for ask in mem::take(&mut self.asks) {
			if let Some(question) = ask.question {
				self.story.answer(question, String::new());
			}
			if let What::Host(host) = ask.what {
				self.tell_host(host, None, false);
			} else if let Some(link) = &self.link {
				link.reply(&ask.request, &ask.nobody());
			}
		}
	}

	fn question(&self, id: QuestionId) -> Option<&Question> {
		self.story
			.conversation()
			.entries
			.iter()
			.rev()
			.find_map(|entry| match &**entry {
				Entry::Question(question) if question.id == id => Some(question),
				_ => None,
			})
	}

	fn open_question(&self) -> Option<QuestionId> {
		self.story
			.conversation()
			.open_question()
			.map(|question| question.id)
	}

	// Settings.

	fn change_model(&mut self, model: Arc<str>) {
		self.changes.push_back(Change::model(&model));
		self.start.model = Some(model);
	}

	fn change_mode(&mut self) {
		let Start {
			agent, mode, boxed, ..
		} = self.start;
		let judged = self.start.judge.is_some();
		self.changes
			.extend(Change::mode(agent, mode, boxed, judged));
	}

	/// It would do things without asking, and nobody would judge them.
	fn is_loose(&self) -> bool {
		let asks = match self.start.agent {
			Agent::Codex => self.settings.codex_asks(),
			_ => self.settings.claude_asks(),
		};
		self.start.judge.is_some() && !asks
	}

	fn is_changing(&self) -> bool {
		self.expected
			.values()
			.any(|it| matches!(it, Expected::Change { .. }))
	}

	/// One at a time, because each answer brings all the settings.
	fn change_next(&mut self) {
		while self.ready && !self.is_changing() {
			let Some(change) = self.changes.pop_front() else {
				return;
			};
			let Some((id, values)) = self.settings.left(&change) else {
				// It may be that there is none such, and then it is not the one in use.
				self.learn_settings();
				continue;
			};
			let params =
				json!({ "sessionId": self.start.session, "configId": id, "value": values[0] });
			let until = Instant::now() + self.limits.change;
			let change = Change { id, values };
			self.ask(
				"session/set_config_option",
				&params,
				Expected::Change { change, until },
			);
		}
	}

	fn not_changed(&mut self, mut change: Change, trouble: &Trouble) {
		change.values.remove(0);
		if change.values.is_empty() {
			if let (
				Phase::Idle { trouble: shown },
				Trouble::NotAvailable { .. } | Trouble::Other { .. },
			) = (&mut self.phase, trouble)
			{
				*shown = Some(trouble.clone());
			}
			self.learn_settings();
		} else {
			self.changes.push_front(change);
		}
	}

	fn learn_settings(&mut self) {
		self.models = self.settings.models();
		if !self.changes.is_empty() || self.is_changing() {
			return;
		}
		if let Some((id, name)) = self.settings.model() {
			self.start.model = Some(id);
			self.story.set_model(name);
		}
		let Start {
			agent, mode, boxed, ..
		} = self.start;
		let judged = self.start.judge.is_some();
		if let Some(mode) = self.settings.mode(agent, boxed, judged, mode) {
			self.take_mode(mode);
		}
	}

	fn take_mode(&mut self, mode: Mode) {
		if mode == Mode::Plan {
			self.before_plan = self.acts();
		}
		self.start.mode = mode;
	}

	/// How much it does without asking when it does not plan.
	fn acts(&self) -> Mode {
		match self.start.mode {
			Mode::Plan => self.before_plan,
			mode => mode,
		}
	}

	// The turns.

	fn ask(&mut self, method: &str, params: &Value, expected: Expected) {
		if let Some(link) = &mut self.link {
			let id = link.ask(method, params);
			self.expected.insert(id, expected);
		}
	}

	/// Does what was waiting for its moment.
	fn advance(&mut self) {
		self.change_next();
		let settled = self.ready && self.changes.is_empty() && !self.is_changing();
		if settled && self.is_loose() {
			let said = "it does not ask before what it does".into();
			return self.lose(Some(Trouble::NotStarted { said }));
		}
		if settled && matches!(self.phase, Phase::Starting { .. }) {
			self.learn_settings();
			self.phase = Phase::Idle {
				trouble: self.greeting.take(),
			};
			self.rested = Some(SystemTime::now());
			self.dirty = true;
		}
		if self.on_hold {
			if let Phase::Working { prompted, .. } = self.phase
				&& !self.is_asking()
			{
				self.cut(prompted);
			}
			return;
		}
		if !self.has_next() {
			return;
		}
		match self.phase {
			Phase::Idle { .. } if settled && self.may_search() != self.searches => {
				self.start_again();
			}
			Phase::Idle { .. } if settled => self.prompt(),
			Phase::Working { .. } if self.can_steer && !self.closed => self.steer(),
			_ => {}
		}
	}

	fn prompt(&mut self) {
		let mut messages: Vec<_> = self.queue.drain(..).collect();
		let goes_on = mem::take(&mut self.unfinished);
		if goes_on {
			messages.insert(0, Message::note(CONTINUE.into()));
		}
		match messages.iter().rfind(|message| message.from.is_some()) {
			Some(last) => self.story.set_voice(last.voice.clone()),
			None if !goes_on => self.story.set_voice(None),
			None => {}
		}
		let params = json!({ "sessionId": self.start.session, "prompt": blocks(&messages, self.start.agent) });
		self.last = messages;
		self.progress = false;
		self.spoken = true;
		self.closed = false;
		self.phase = Phase::Working {
			prompted: true,
			heard: Instant::now(),
		};
		self.story.begin_turn();
		self.show_ask();
		self.ask("session/prompt", &params, Expected::End);
		self.dirty = true;
	}

	fn steer(&mut self) {
		let messages: Vec<_> = self.queue.drain(..).collect();
		if let Some(last) = (messages.iter()).rfind(|message| message.from.is_some()) {
			self.story.set_voice(last.voice.clone());
		}
		let params = json!({
			"sessionId": self.start.session,
			"prompt": blocks(&messages, self.start.agent),
			"_meta": { "steering": { "idleBehavior": "promptRequired" } },
		});
		self.ask("_session/steering", &params, Expected::Steer(messages));
		self.dirty = true;
	}

	/// The turn ended, and the program is there for another.
	fn rest(&mut self, trouble: Option<Trouble>) {
		// The ones it goes on without can still be answered. It can also leave a tool waiting behind the
		// turn, and come back when that ends.
		let waits = |ask: &Asked| match &ask.what {
			What::Host(host) => trouble.is_none() && host.is_wanted_by_tool(),
			What::Permission(_) | What::Form(_) => !ask.stops,
		};
		let (left, gone) = mem::take(&mut self.asks).into_iter().partition(waits);
		self.asks = gone;
		self.withdraw_all();
		self.asks = left;
		self.story.end_turn();
		self.closed = false;
		self.held |= trouble.is_some();
		if let Some(Trouble::NoQuota { .. }) = trouble {
			self.unfinished |= self.progress;
		}
		self.phase = Phase::Idle { trouble };
		self.rested = Some(SystemTime::now());
	}

	/// There is no program any more, or there will not be.
	fn lose(&mut self, trouble: Option<Trouble>) {
		if let Some(link) = self.link.take() {
			link.close(Duration::ZERO);
		}
		self.ready = false;
		self.ending = None;
		self.changes.clear();
		let mut unheard = Vec::new();
		for expected in mem::take(&mut self.expected).into_values() {
			match expected {
				Expected::Steer(messages) => unheard.extend(messages),
				Expected::End if !self.progress => unheard.append(&mut self.last),
				_ => {}
			}
		}
		self.put_back(unheard);
		// A question can be answered when it comes back. A permission was for that moment.
		for ask in mem::take(&mut self.asks) {
			if let Some(question) = ask.question.filter(|_| ask.is_permission()) {
				self.story.answer(question, String::new());
			}
			if let What::Host(host) = ask.what {
				self.tell_host(host, None, false);
			}
		}
		self.story.remember(false);
		self.story.interrupt();
		self.story.end_turn();
		if !self.spoken {
			self.start.session = None;
		}
		self.held = true;
		self.phase = Phase::Gone { trouble };
		self.dirty = true;
	}

	// The time.

	fn on_time(&mut self) {
		let now = Instant::now();
		if self.ending.is_some_and(|ending| now >= ending) {
			let said = self
				.link
				.as_ref()
				.map(Link::last_complaint)
				.unwrap_or_default();
			let trouble = match self.phase {
				Phase::Starting { .. } => Some(Trouble::NotStarted { said }),
				Phase::Stopping { .. } => None,
				_ => Some(Trouble::Died { said }),
			};
			return self.lose(trouble);
		}
		match self.phase {
			Phase::Starting { until } if now >= until => {
				let said = self
					.link
					.as_ref()
					.map(Link::last_complaint)
					.unwrap_or_default();
				return self.lose(Some(Trouble::NotStarted { said }));
			}
			Phase::Stopping { until } if now >= until => return self.lose(None),
			Phase::Working {
				prompted: false,
				heard,
			} if now >= heard + self.quiet() => {
				self.rest(None);
				self.dirty = true;
			}
			_ => {}
		}
		let late = self
			.expected
			.iter()
			.find_map(|(id, expected)| match expected {
				Expected::Change { until, .. } if now >= *until => Some(*id),
				_ => None,
			});
		if let Some(Expected::Change { change, .. }) = late.and_then(|id| self.expected.remove(&id))
		{
			self.not_changed(change, &Trouble::Busy);
		}
		if now >= self.ticked + TICK {
			self.ticked = now;
			self.leave_unwanted();
			// Something it started can keep its output open after it is gone.
			if self.ending.is_none() && self.link.as_ref().is_some_and(Link::ended) {
				self.ending = Some(now + TICK);
			}
			if matches!(self.phase, Phase::Working { .. }) && !self.is_asking() {
				self.story.tick();
				self.dirty = true;
			}
		}
	}

	fn quiet(&self) -> Duration {
		if self.is_asking() {
			Duration::from_secs(24 * 3600)
		} else if self.story.is_busy() {
			self.limits.quiet_in_call
		} else {
			self.limits.quiet
		}
	}

	fn is_asking(&self) -> bool {
		self.asks.iter().any(|ask| ask.stops)
	}

	/// When there is something to do even if nothing arrives.
	fn next(&self) -> Instant {
		let mut next = self.ticked + TICK;
		if let Phase::Idle { .. } | Phase::Gone { .. } = self.phase
			&& self.link.is_none()
		{
			next += Duration::from_secs(3600);
		}
		let mut sooner = |other: Instant| next = next.min(other);
		if self.dirty {
			sooner(self.told.map_or_else(Instant::now, |told| told + PICTURE));
		}
		self.ending.into_iter().for_each(&mut sooner);
		match self.phase {
			Phase::Starting { until } | Phase::Stopping { until } => sooner(until),
			Phase::Working {
				prompted: false,
				heard,
			} => sooner(heard + self.quiet()),
			_ => {}
		}
		next
	}

	fn publish(&mut self) -> bool {
		if !self.dirty || self.told.is_some_and(|told| told.elapsed() < PICTURE) {
			return true;
		}
		self.dirty = false;
		self.told = Some(Instant::now());
		let live = self.live();
		(self.tell)(live)
	}

	fn live(&mut self) -> Live {
		let is_working = matches!(self.phase, Phase::Working { prompted: true, .. });
		let now = match &self.phase {
			Phase::Starting { .. } => Now::Starting,
			// It is not at rest: it only waits for a change of its settings.
			Phase::Idle { .. } if self.has_next() => Now::Working {
				doing: Doing::Thinking {
					about: String::new(),
				},
				step: self.story.step(),
			},
			Phase::Idle { .. } if self.is_asking() => Now::Asking,
			Phase::Idle { trouble } => Now::Idle {
				trouble: trouble.clone(),
			},
			Phase::Working { .. } if self.is_asking() => Now::Asking,
			Phase::Working { .. } => Now::Working {
				doing: self.story.doing(),
				step: self.story.step(),
			},
			Phase::Stopping { .. } => Now::Stopping,
			Phase::Gone { trouble } => Now::Gone {
				trouble: trouble.clone(),
			},
		};
		Live {
			conversation: self.story.conversation().clone(),
			now,
			rested: self.rested,
			ask: self.asks.front().and_then(|ask| self.drawn(ask)),
			session: self.start.session.clone().filter(|_| self.spoken),
			mode: self.start.mode,
			duty: self.start.duty,
			model: self.start.model.clone(),
			models: self.models.clone(),
			unsent: self.unsent(),
			spent: Spent {
				tokens: self.tokens,
				worked: self.story.worked(),
			},
			quota: self.quota,
			failing: self.story.failing(),
			ran: self.story.take_ran(),
			opened: self.story.take_opened(),
			began: self.story.turn_began(),
			unfinished: self.unfinished || (self.progress && is_working),
		}
	}

	/// Until something comes back, it is not known that what was sent arrived.
	fn unsent(&self) -> Vec<Unsent> {
		let sent = self.expected.values().flat_map(|expected| match expected {
			Expected::End if !self.progress => &self.last[..],
			Expected::Steer(messages) => messages,
			_ => &[],
		});
		let messages = sent.chain(&self.queue);
		messages
			.filter_map(|message| message.from.clone())
			.collect()
	}

	/// It is in a turn that it was told to begin.
	fn is_prompted(&self) -> bool {
		let mut expected = self.expected.values();
		expected.any(|it| matches!(it, Expected::End))
	}

	/// There is something to send, and nothing that holds it.
	fn has_next(&self) -> bool {
		!self.held && !self.on_hold && (self.unfinished || !self.queue.is_empty())
	}

	fn drawn(&self, ask: &Asked) -> Option<Ask> {
		let shown = ask.shown();
		let kind = match (shown.choices, &ask.what) {
			(Some(choices), _) if ask.is_plan() => AskKind::Plan { choices },
			(Some(choices), What::Permission(permission)) => {
				let wants = self
					.story
					.doing_in(&permission.call.tool_call_id.to_string());
				AskKind::Permission { wants, choices }
			}
			(Some(choices), What::Host(host)) => {
				let what = host.rule.name().to_owned();
				let wants = Doing::Browsing { what };
				AskKind::Permission { wants, choices }
			}
			(Some(choices), What::Form(_)) => {
				let wants = Doing::Using { what: shown.text };
				AskKind::Permission { wants, choices }
			}
			(None, _) => AskKind::Question,
		};
		Some(Ask {
			question: ask.question?,
			kind,
			details: shown.details,
			several: shown.several,
			limit: ask.limit.clone(),
		})
	}
}

const CANCELLED: i64 = -32800;
const CONTINUE: &str = "Continue from where you left off.";

/// Without a box, nothing is done without asking.
fn allowed(mode: Mode, boxed: bool) -> Mode {
	if mode == Mode::Free && !boxed {
		Mode::Careful
	} else {
		mode
	}
}

fn hello(bare: bool) -> Value {
	let mut hello = json!({
		"protocolVersion": 1,
		"clientInfo": { "name": "astreo", "title": "Astreo", "version": env!("CARGO_PKG_VERSION") },
		"clientCapabilities": {
			// Without forms, the agents have no way to ask and do not.
			"elicitation": { "form": {} },
			"session": { "tokenUsage": {} },
			"_meta": { "terminal_output": true, "terminal_output_delta": true },
		},
	});
	if bare {
		// Else a warning of the program comes as words of who is speaking.
		hello["clientCapabilities"]["session"]["notices"] = json!({});
	}
	hello
}

/// The only no that Codex takes to a change of files. What is said to it after that is lost, until
/// there is another turn.
fn ends_turn(reply: &Value) -> bool {
	reply["outcome"]["optionId"] == "cancel"
}

fn is_not_found(failure: &Failure) -> bool {
	let said = failure.message.to_lowercase();
	failure.code == NOT_FOUND
		|| said.contains("no conversation found")
		|| said.contains("no rollout found")
		|| said.contains("session not found")
}

fn blocks(messages: &[Message], agent: Agent) -> Vec<ContentBlock> {
	let mut blocks = Vec::new();
	for message in messages {
		let text = match agent {
			Agent::Codex => codex::words(&message.text),
			_ => &message.text,
		};
		if !text.trim().is_empty() {
			blocks.push(ContentBlock::Text(TextContent::new(text)));
		}
		blocks.extend(message.attachments.iter().map(Attachment::block));
	}
	blocks
}
