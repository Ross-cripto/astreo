use std::{
	collections::{HashMap, HashSet},
	fs,
	hash::{DefaultHasher, Hash, Hasher},
	mem,
	path::{Path, PathBuf},
	sync::Arc,
	time::{Duration, Instant, SystemTime},
};

use agent_client_protocol_schema::v1::{
	ContentBlock, ContentChunk, Diff, Meta, Plan, PlanEntryStatus, SessionUpdate, ToolCallContent,
	ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind,
};
use serde_json::Value;

use super::{
	ask::Shown,
	codex,
	lines::Lines,
	live::{Doing, Failing, Ran},
	outcome::{failure, outcome, without_colours, without_times},
};
use crate::{
	Called, CodeLine, CodeText, Context, Conversation, Entry, LineId, Outcome, PlanStep, Preview,
	Question, QuestionId, Said, Step, Work, Written,
	audit::test_counts,
	others::words,
	previews,
	syntax::{Pieces, Syntax, line_without_end},
	tools,
};

/// Turns what the agent tells into the conversation.
///
/// Entries are never moved nor taken away, except the last one, so a place in the list
/// is good for as long as the story lives.
pub(super) struct Story {
	conversation: Arc<Conversation>,
	folder: Folder,
	clock: Clock,
	/// Who the agent speaks as. Nothing when it is itself.
	voice: Option<Called>,
	/// Until when the time of this turn is already in some work.
	counted: Duration,
	/// Where the entries of this turn start.
	began: usize,
	/// The work that is being filled, which is always the last entry.
	work: Option<usize>,
	message: Option<Message>,
	plan: Option<Place>,
	/// The step of the plan it is in.
	step: Option<String>,
	calls: HashMap<String, Call>,
	/// The calls that have not finished, in the order they started.
	open: Vec<String>,
	/// The calls joined in one step, by where it is.
	looks: HashMap<Place, Vec<String>>,
	/// What the person said no to.
	refused: HashSet<String>,
	thought: String,
	focus: Focus,
	/// It is being told what was said another day.
	remembering: bool,
	/// The commands that ended and that nobody has been told of.
	ran: Vec<Ran>,
	/// The same for the files and the pages that it looked at.
	opened: Vec<(SystemTime, String)>,
	/// When this turn started, by the clock of the files.
	turn: Option<SystemTime>,
	/// How many times each failure came: what failed, and with what.
	failures: HashMap<(String, u64), Failing>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place {
	entry: usize,
	step: usize,
}

struct Message {
	id: Option<String>,
	entry: usize,
}

enum Focus {
	Thinking,
	Writing,
	Call(String),
}

#[derive(Default)]
struct Call {
	kind: ToolKind,
	name: String,
	title: String,
	command: Option<String>,
	/// What it looks for, or the page it opens.
	what: Option<String>,
	paths: Vec<PathBuf>,
	changes: Vec<(String, Lines)>,
	erases: Vec<PathBuf>,
	output: String,
	said: String,
	/// The last lines of an edit that has not ended.
	written: Vec<(u32, CodeText)>,
	exit: Option<i64>,
	end: Option<End>,
	compacts: bool,
	/// It goes on by itself behind the agent, and how it ends is not known.
	behind: bool,
	since: Duration,
	until: Option<Duration>,
	entry: Option<usize>,
	steps: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
	Well,
	Badly,
	Refused,
	Interrupted,
}

/// What is kept of what a command prints: enough to find how it ended.
const OUTPUT: usize = 64 * 1024;

impl Story {
	pub fn new(folder: &Path, conversation: Arc<Conversation>) -> Self {
		Self {
			conversation,
			folder: Folder::new(folder),
			clock: Clock::default(),
			voice: None,
			counted: Duration::ZERO,
			began: 0,
			work: None,
			message: None,
			plan: None,
			step: None,
			calls: HashMap::new(),
			open: Vec::new(),
			looks: HashMap::new(),
			refused: HashSet::new(),
			thought: String::new(),
			focus: Focus::Thinking,
			remembering: false,
			ran: Vec::new(),
			opened: Vec::new(),
			turn: None,
			failures: HashMap::new(),
		}
	}

	pub fn conversation(&self) -> &Arc<Conversation> {
		&self.conversation
	}

	pub fn is_empty(&self) -> bool {
		self.conversation.entries.is_empty()
	}

	pub fn set_model(&mut self, name: String) {
		if self.conversation.model != name {
			Arc::make_mut(&mut self.conversation).model = name;
		}
	}

	pub fn set_voice(&mut self, voice: Option<Called>) {
		self.voice = voice;
	}

	/// While it lasts, what arrives was said another day.
	pub fn remember(&mut self, remembering: bool) {
		if self.remembering && !remembering {
			self.end_turn();
		}
		self.remembering = remembering;
	}

	pub fn begin_turn(&mut self) {
		self.calls.retain(|_, call| call.end.is_none());
		self.open.clear();
		self.looks.clear();
		self.refused.clear();
		self.plan = None;
		self.step = None;
		self.message = None;
		self.think();
		if !self.remembering {
			self.clock.run();
			self.turn = Some(SystemTime::now());
		}
		self.counted = self.clock.now();
		self.began = self.conversation.entries.len();
	}

	/// Claude says an error as one more message before it fails with it. It is told once, apart.
	/// Codex fails without a word, and the error is the message that has no name: `error` is `None`.
	/// Returns what it said, and whether nothing else came in this turn.
	pub fn take_back(&mut self, error: Option<&str>) -> Option<(String, bool)> {
		let (last, before) = self.conversation.entries[self.began..].split_last()?;
		let is_own = |message: &Message| message.entry + 1 == self.conversation.entries.len();
		let said = match &**last {
			Entry::Agent { text } => text.trim().to_owned(),
			Entry::Called(called) if self.message.as_ref().is_some_and(is_own) => {
				called.text().trim().to_owned()
			}
			_ => return None,
		};
		let unnamed = || matches!(&self.message, Some(message) if message.id.is_none());
		if said.is_empty() || !error.map_or_else(unnamed, |error| error.contains(&said)) {
			return None;
		}
		let alone = before
			.iter()
			.all(|it| matches!(&**it, Entry::Person { .. } | Entry::Files { .. }));
		Arc::make_mut(&mut self.conversation).entries.pop();
		self.message = None;
		Some((said, alone))
	}

	/// What was not finished will not be. The turn can take a while to end.
	pub fn interrupt(&mut self) {
		self.count();
		for id in std::mem::take(&mut self.open) {
			if let Some(call) = self.calls.get_mut(&id) {
				call.end = Some(End::Interrupted);
				call.until = Some(self.clock.now());
			}
			self.draw(&id);
		}
		self.think();
	}

	pub fn end_turn(&mut self) {
		self.count();
		// An edit that never said how it ended is not being written any more.
		for id in self.open.clone() {
			if let Some(call) = self.calls.get_mut(&id)
				&& call.kind == ToolKind::Edit
			{
				call.end = Some(End::Interrupted);
				call.until = Some(self.clock.now());
				self.draw(&id);
			}
		}
		// What is left goes on without the turn, such as a server it started.
		self.open.clear();
		self.close_work();
		self.message = None;
		self.think();
		self.clock.stop();
	}

	/// The time it waits for the person is not time of work.
	pub fn wait(&mut self, waiting: bool) {
		if waiting {
			self.clock.stop();
		} else {
			self.clock.run();
		}
	}

	pub fn worked(&self) -> Duration {
		self.clock.now()
	}

	/// Puts the time that has passed in what is being done.
	pub fn tick(&mut self) {
		self.count();
		for id in self.open.clone() {
			self.draw(&id);
		}
	}

	/// Whether it is in the middle of something, besides talking.
	pub fn is_busy(&self) -> bool {
		!self.open.is_empty()
	}

	pub fn person(&mut self, text: Written, files: Vec<PathBuf>) {
		self.count();
		self.close_work();
		if !text.is_empty() {
			self.push(Entry::Person { text });
		}
		if !files.is_empty() {
			self.push(Entry::Files { paths: files });
		}
	}

	/// A message of the agent that does not arrive little by little.
	pub fn says(&mut self, text: &str) {
		let text = text.trim();
		let is_it = |entry: &Arc<Entry>| entry.said().is_some_and(|said| said.trim() == text);
		// It can have said the same just before.
		if !text.is_empty() && !self.conversation.entries.iter().rev().take(3).any(is_it) {
			self.count();
			self.close_work();
			self.push(self.own(text.into()));
		}
	}

	/// What the agent says, as who it is now.
	fn own(&self, text: String) -> Entry {
		match &self.voice {
			Some(voice) => Entry::Called(Called {
				said: vec![Said::Text(text)],
				..voice.clone()
			}),
			None => Entry::Agent { text },
		}
	}

	/// Something that is not of this agent.
	pub fn shows(&mut self, entry: Entry) {
		self.count();
		self.close_work();
		self.push(entry);
	}

	pub fn remembers(&mut self, line: LineId, text: String) {
		self.count();
		self.close_work();
		self.push(Entry::Remembered { line, text });
	}

	/// What the turn left to see, unless the person has said something after `before` entries.
	pub fn leaves(
		&mut self,
		name: String,
		previews: Vec<Preview>,
		paths: Vec<String>,
		before: usize,
	) {
		let after = self.conversation.entries.get(before..).unwrap_or_default();
		if after.iter().any(|it| matches!(**it, Entry::Person { .. })) {
			return;
		}
		self.close_work();
		self.push(Entry::Result {
			name,
			previews,
			paths,
		});
	}

	pub fn turn_began(&self) -> Option<SystemTime> {
		self.turn
	}

	pub fn take_opened(&mut self) -> Vec<(SystemTime, String)> {
		mem::take(&mut self.opened)
	}

	pub fn ask(&mut self, shown: Shown, about: Option<CodeLine>) -> QuestionId {
		self.count();
		self.close_work();
		let ids = self
			.conversation
			.entries
			.iter()
			.filter_map(|entry| match &**entry {
				Entry::Question(question) => Some(question.id.0),
				_ => None,
			});
		let id = QuestionId(ids.max().unwrap_or_default() + 1);
		self.push(Entry::Question(Question {
			id,
			text: shown.text,
			options: shown.options,
			details: shown.details,
			about,
			answer: None,
		}));
		id
	}

	/// An empty answer leaves it without one.
	pub fn answer(&mut self, id: QuestionId, answer: String) {
		let conversation = Arc::make_mut(&mut self.conversation);
		for entry in conversation.entries.iter_mut().rev() {
			if matches!(&**entry, Entry::Question(question) if question.id == id)
				&& let Entry::Question(question) = Arc::make_mut(entry)
			{
				question.answer = Some(answer);
				return;
			}
		}
	}

	/// How the agent names the tool of a call, if it does.
	pub fn tool(&self, call: &str) -> &str {
		self.calls.get(call).map_or("", |call| &call.name)
	}

	/// The files that a call deletes, or will.
	pub fn erases(&self, call: &str) -> &[PathBuf] {
		self.calls.get(call).map_or(&[], |call| &call.erases)
	}

	pub fn refuse(&mut self, call: String) {
		self.refused.insert(call);
	}

	/// What it is doing in this moment.
	pub fn doing(&self) -> Doing {
		match &self.focus {
			Focus::Writing => Doing::Writing,
			Focus::Thinking => Doing::Thinking {
				about: last_thought(&self.thought),
			},
			Focus::Call(id) => match self.calls.get(id) {
				Some(call) => self.wants(call),
				None => Doing::Thinking {
					about: String::new(),
				},
			},
		}
	}

	/// What a call it asks permission for does.
	pub fn doing_in(&self, call: &str) -> Doing {
		match self.calls.get(call) {
			Some(call) => self.wants(call),
			None => Doing::Using {
				what: String::new(),
			},
		}
	}

	fn wants(&self, call: &Call) -> Doing {
		if call.compacts {
			return Doing::Compacting;
		}
		let path = || match (call.changes.first(), call.paths.first()) {
			(Some((path, _)), _) => path.clone(),
			(None, Some(path)) => self.folder.show(path),
			(None, None) => one_line(&call.title),
		};
		match call.kind {
			// Claude tells of a command before it has written it.
			_ if is_hidden(call) || call.name == "Bash" && call.command.is_none() => {
				Doing::Thinking {
					about: String::new(),
				}
			}
			ToolKind::Edit | ToolKind::Delete | ToolKind::Move => Doing::Editing { path: path() },
			_ if call.runs() => Doing::Running { line: call.line() },
			ToolKind::Read => Doing::Looking { at: path() },
			ToolKind::Search => Doing::Looking {
				at: call.looks_for(),
			},
			ToolKind::Fetch => Doing::Browsing {
				what: call.looks_for(),
			},
			_ => Doing::Using {
				what: one_line(&call.title),
			},
		}
	}

	/// The step of its plan it is in.
	pub fn step(&self) -> Option<String> {
		self.step.clone()
	}

	/// The code a call is about, when it is known.
	pub fn about_call(&self, fields: &ToolCallUpdateFields) -> Option<CodeLine> {
		let diff = fields
			.content
			.iter()
			.flatten()
			.find_map(|content| match content {
				ToolCallContent::Diff(diff) => Some(diff),
				_ => None,
			});
		if let Some(diff) = diff {
			return self.folder.changed_line(diff);
		}
		let place = fields
			.locations
			.iter()
			.flatten()
			.find(|place| place.line.is_some())?;
		self.folder.line(&place.path, place.line?)
	}

	/// The code a text mentions, as in `src/main.rs:12`.
	pub fn about_text(&self, text: &str) -> Option<CodeLine> {
		text.split(|it: char| it.is_whitespace() || "`'\"()[],;".contains(it))
			.find_map(|word| {
				let mut parts = word.trim_end_matches(['.', '?', '!', ':']).split(':');
				let path = parts.next().filter(|path| !path.is_empty())?;
				let line = parts.next()?.split('-').next()?.parse().ok()?;
				self.folder.line(Path::new(path), line)
			})
	}

	/// Takes something the agent tells. Whether it means that it is at work.
	pub fn hear(&mut self, update: SessionUpdate) -> bool {
		match update {
			SessionUpdate::UserMessageChunk(chunk) if self.remembering => self.hear_person(chunk),
			SessionUpdate::AgentMessageChunk(chunk) => self.hear_message(chunk),
			SessionUpdate::AgentThoughtChunk(chunk) => self.hear_thought(chunk),
			SessionUpdate::ToolCall(call) => {
				let fields = ToolCallUpdateFields::new()
					.kind(call.kind)
					.status(call.status)
					.title(call.title)
					.name(call.name)
					.content(call.content)
					.locations(call.locations)
					.raw_input(call.raw_input)
					.raw_output(call.raw_output);
				self.hear_call(ToolCallUpdate::new(call.tool_call_id, fields).meta(call.meta));
				true
			}
			SessionUpdate::ToolCallUpdate(call) => {
				self.hear_call(call);
				false
			}
			SessionUpdate::Plan(plan) => {
				self.hear_plan(plan);
				false
			}
			SessionUpdate::UsageUpdate(usage) => {
				let context = Context {
					used: usage.used,
					total: usage.size,
				};
				if self.conversation.context != context {
					Arc::make_mut(&mut self.conversation).context = context;
				}
				false
			}
			_ => false,
		}
	}

	fn hear_person(&mut self, chunk: ContentChunk) -> bool {
		let id = chunk.message_id.map(|id| id.to_string());
		let Some(text) = text(&chunk.content) else {
			return false;
		};
		let same = self
			.message
			.as_ref()
			.filter(|message| id.is_some() && message.id == id);
		if let Some(entry) = same.map(|message| message.entry)
			&& let Entry::Person { text: said } = self.entry(entry)
		{
			said.push_str(text);
		} else if !text.trim().is_empty() {
			self.end_turn();
			self.begin_turn();
			self.person(text.into(), Vec::new());
			self.message = Some(Message {
				id,
				entry: self.last(),
			});
		}
		true
	}

	fn hear_message(&mut self, chunk: ContentChunk) -> bool {
		if from_helper(&chunk.meta) {
			return false;
		}
		let id = chunk.message_id.map(|id| id.to_string());
		let text = match &chunk.content {
			ContentBlock::ResourceLink(link) => format!("[{}]({})", link.name, link.uri),
			other => match text(other) {
				Some(text) => text.to_owned(),
				None => return false,
			},
		};
		self.focus = Focus::Writing;
		self.thought.clear();
		let current = self.message.as_ref().filter(|message| message.id == id);
		if let Some(entry) = current.map(|message| message.entry)
			&& let Some(said) = self.entry(entry).said_mut()
		{
			said.push_str(&text);
		} else if !text.trim().is_empty() {
			self.count();
			self.close_work();
			self.push(self.own(text.trim_start().into()));
			self.message = Some(Message {
				id,
				entry: self.last(),
			});
		}
		true
	}

	fn hear_thought(&mut self, chunk: ContentChunk) -> bool {
		if from_helper(&chunk.meta) {
			return false;
		}
		if !matches!(self.focus, Focus::Thinking) {
			self.think();
		}
		if let Some(text) = text(&chunk.content) {
			self.thought.push_str(text);
			keep_end(&mut self.thought, OUTPUT);
		}
		true
	}

	fn hear_plan(&mut self, plan: Plan) {
		let doing = plan
			.entries
			.iter()
			.find(|entry| entry.status == PlanEntryStatus::InProgress);
		self.step = doing.map(|entry| one_line(&entry.content));
		let steps: Vec<_> = plan
			.entries
			.into_iter()
			.map(|entry| PlanStep {
				done: entry.status == PlanEntryStatus::Completed,
				text: entry.content,
			})
			.collect();
		if steps.is_empty() {
			return;
		}
		self.count();
		let place = match self.plan {
			Some(place) => place,
			None => {
				let entry = self.open_work();
				let place = self.add_step(entry, Step::Plan { steps: Vec::new() });
				*self.plan.insert(place)
			}
		};
		self.set_step(place, Step::Plan { steps });
	}

	/// What a permission is for. What was already told of it says more.
	pub fn hear_asked(&mut self, mut call: ToolCallUpdate) {
		if self.calls.contains_key(&*call.tool_call_id.0) {
			call.fields.title = None;
			call.fields.kind = None;
		}
		self.hear_call(call);
	}

	fn hear_call(&mut self, update: ToolCallUpdate) {
		self.count();
		let id = update.tool_call_id.to_string();
		let now = self.clock.now();
		let refused = self.refused.contains(&id);
		let call = self.calls.entry(id.clone()).or_insert_with(|| Call {
			since: now,
			..Call::default()
		});
		call.learn(
			update.fields,
			update.meta.as_ref(),
			&self.folder,
			now,
			refused,
		);
		let is_over = call.end.is_some();
		let ends = call.until.is_none() && is_over;
		if ends {
			call.until = Some(now);
		}
		if is_hidden(call) && !call.compacts {
			return;
		}
		if is_over {
			self.open.retain(|open| *open != id);
			if matches!(&self.focus, Focus::Call(focus) if *focus == id) {
				match self.open.last() {
					Some(other) => self.focus = Focus::Call(other.clone()),
					None => self.think(),
				}
			}
		} else {
			if !self.open.contains(&id) {
				self.open.push(id.clone());
			}
			self.focus = Focus::Call(id.clone());
		}
		self.draw(&id);
		if ends && !self.remembering {
			self.note_failure(&id);
			self.note_run(&id);
			self.note_opened(&id);
		}
	}

	fn note_run(&mut self, id: &str) {
		let Some(call) = self.calls.get(id) else {
			return;
		};
		let (true, Some(line), Some(end)) = (call.runs(), &call.command, call.end) else {
			return;
		};
		// The tool that runs things apart knows better how they ended, and tells it.
		if call.behind || end == End::Refused || call.name == tools::RUN {
			return;
		}
		let ended = SystemTime::now();
		let took = call.until.unwrap_or(call.since) - call.since;
		let output = match call.output.trim() {
			"" => &call.said,
			_ => &call.output,
		};
		let exit = call.exit.unwrap_or(i64::from(end != End::Well));
		self.ran.push(Ran {
			line: line.clone(),
			started: ended - took,
			ended,
			exit: (end != End::Interrupted).then_some(exit as i32),
			output: output.clone(),
		});
	}

	/// A file that it read, or a page of what the task serves, by a tool whose end we see.
	fn note_opened(&mut self, id: &str) {
		let Some(call) = self.calls.get(id) else {
			return;
		};
		if !call.went_well() {
			return;
		}
		let now = SystemTime::now();
		match call.kind {
			ToolKind::Read => {
				let files = call.paths.iter().map(|path| self.folder.show(path));
				let results = files.filter(|path| previews::is_result(path));
				self.opened.extend(results.map(|path| (now, path)));
			}
			ToolKind::Fetch => {
				let page = call.what.as_deref().filter(|it| is_of_the_task(it));
				self.opened.extend(page.map(|page| (now, page.to_owned())));
			}
			_ => {}
		}
	}

	pub fn take_ran(&mut self) -> Vec<Ran> {
		mem::take(&mut self.ran)
	}

	/// The same failure is the same command, or the same tool over the same thing, that ends badly
	/// saying the same, times apart, without having gone well in between.
	fn note_failure(&mut self, id: &str) {
		let Some(call) = self.calls.get(id) else {
			return;
		};
		let what = call.command.clone().unwrap_or_else(|| {
			let subject = call.subject(&self.folder);
			format!("{:?} {subject}", call.kind)
		});
		if call.went_well() {
			self.failures.retain(|(failed, _), _| *failed != what);
			return;
		}
		let said = match call.output.trim() {
			"" => &call.said,
			output => output,
		};
		let said = without_times(said);
		// One that says nothing, such as a search without results, is not a failure to anybody.
		if said.is_empty() || matches!(call.end, Some(End::Refused | End::Interrupted)) {
			return;
		}
		let mut hasher = DefaultHasher::new();
		said.hash(&mut hasher);
		let failing = (self.failures.entry((what, hasher.finish()))).or_insert(Failing {
			what: call.subject(&self.folder),
			times: 0,
		});
		failing.times += 1;
	}

	pub fn failing(&self) -> Option<Failing> {
		self.failures
			.values()
			.max_by_key(|failing| failing.times)
			.cloned()
	}

	/// What failed until now does not count any more.
	pub fn forgive(&mut self) {
		self.failures.clear();
	}

	fn think(&mut self) {
		self.thought.clear();
		self.focus = Focus::Thinking;
	}

	/// Puts a call in the conversation as it is now.
	fn draw(&mut self, id: &str) {
		let Some(call) = self.calls.get(id) else {
			return;
		};
		if is_hidden(call) {
			return;
		}
		let entry = match call.entry {
			Some(entry) => entry,
			None => self.open_work(),
		};
		let Some(call) = self.calls.get_mut(id) else {
			return;
		};
		call.entry = Some(entry);
		let steps = match call.steps(self.clock.now(), &self.folder) {
			Drawn::Nothing => return,
			Drawn::Look => return self.draw_look(id, entry),
			Drawn::Steps(steps) => steps,
		};
		let drawn = call.steps.clone();
		for (at, step) in steps.into_iter().enumerate() {
			match drawn.get(at) {
				Some(place) => self.set_step(
					Place {
						entry,
						step: *place,
					},
					step,
				),
				None => {
					let place = self.add_step(entry, step);
					if let Some(call) = self.calls.get_mut(id) {
						call.steps.push(place.step);
					}
				}
			}
		}
	}

	/// Reading ten files one after another is one thing to tell, not ten.
	fn draw_look(&mut self, id: &str, entry: usize) {
		let drawn = self
			.calls
			.get(id)
			.and_then(|call| call.steps.first().copied());
		let last = self.steps(entry).len().checked_sub(1);
		let place = match drawn
			.or(last.filter(|step| self.looks.contains_key(&Place { entry, step: *step })))
		{
			Some(step) => Place { entry, step },
			None => self.add_step(
				entry,
				Step::Look {
					files: Vec::new(),
					searches: Vec::new(),
					seconds: 0.,
				},
			),
		};
		if drawn.is_none() {
			self.looks.entry(place).or_default().push(id.into());
			if let Some(call) = self.calls.get_mut(id) {
				call.steps.push(place.step);
			}
		}
		let (mut files, mut searches) = (Vec::new(), Vec::new());
		let (mut since, mut until) = (Duration::MAX, Duration::ZERO);
		for call in self.looks[&place]
			.iter()
			.filter_map(|id| self.calls.get(id))
		{
			since = since.min(call.since);
			until = until.max(call.until.unwrap_or(call.since));
			let (list, what) = match (call.kind, call.paths.first()) {
				(ToolKind::Read, Some(path)) => (&mut files, self.folder.show(path)),
				(ToolKind::Read, None) => (&mut files, one_line(&call.title)),
				_ => (&mut searches, call.looks_for()),
			};
			if !list.contains(&what) {
				list.push(what);
			}
		}
		let seconds = until.saturating_sub(since).as_secs_f32();
		self.set_step(
			place,
			Step::Look {
				files,
				searches,
				seconds,
			},
		);
	}

	fn count(&mut self) {
		let now = self.clock.now();
		let running = || {
			self.open
				.iter()
				.rev()
				.find_map(|id| self.calls.get(id)?.entry)
		};
		// Without a work, the time is for the one that comes.
		let Some(entry) = self.work.or_else(running) else {
			return;
		};
		let passed = round(now).saturating_sub(round(self.counted));
		self.counted = now;
		if passed > 0
			&& let Entry::Work(work) = self.entry(entry)
		{
			work.seconds += passed;
		}
	}

	fn open_work(&mut self) -> usize {
		if let Some(work) = self.work {
			return work;
		}
		self.push(Entry::Work(Work::default()));
		let work = self.last();
		self.work = Some(work);
		self.count();
		work
	}

	fn close_work(&mut self) {
		let Some(entry) = self.work.take() else {
			return;
		};
		// It can still be filled by what has not finished.
		let waits = self.open.iter().any(|id| {
			self.calls
				.get(id)
				.is_some_and(|call| call.entry == Some(entry))
		});
		if !waits && self.steps(entry).is_empty() && entry == self.last() {
			Arc::make_mut(&mut self.conversation).entries.pop();
		} else if let Entry::Work(work) = self.entry(entry) {
			work.ended = true;
		}
	}

	fn last(&self) -> usize {
		self.conversation.entries.len().saturating_sub(1)
	}

	fn push(&mut self, entry: Entry) {
		Arc::make_mut(&mut self.conversation)
			.entries
			.push(Arc::new(entry));
	}

	/// Copies the entry when somebody else is looking at it, and only that one.
	fn entry(&mut self, at: usize) -> &mut Entry {
		Arc::make_mut(&mut Arc::make_mut(&mut self.conversation).entries[at])
	}

	fn steps(&self, entry: usize) -> &[Step] {
		match self.conversation.entries.get(entry).map(|entry| &**entry) {
			Some(Entry::Work(work)) => &work.steps,
			_ => &[],
		}
	}

	fn add_step(&mut self, entry: usize, step: Step) -> Place {
		let at = self.steps(entry).len();
		if let Entry::Work(work) = self.entry(entry) {
			work.steps.push(step);
			work.files = Work::changed(&work.steps);
		}
		Place { entry, step: at }
	}

	fn set_step(&mut self, place: Place, step: Step) {
		if self.steps(place.entry).get(place.step) != Some(&step)
			&& let Entry::Work(work) = self.entry(place.entry)
		{
			work.steps[place.step] = step;
			work.files = Work::changed(&work.steps);
		}
	}
}

enum Drawn {
	/// It is too soon to tell.
	Nothing,
	Look,
	Steps(Vec<Step>),
}

impl Call {
	fn learn(
		&mut self,
		fields: ToolCallUpdateFields,
		meta: Option<&Meta>,
		folder: &Folder,
		now: Duration,
		refused: bool,
	) {
		if let Some(kind) = fields.kind {
			self.kind = kind;
		}
		if let Some(name) = fields.name {
			self.name = name;
		}
		if let Some(title) = fields.title {
			self.title = title;
		}
		if let Some(places) = fields.locations.filter(|places| !places.is_empty()) {
			self.paths = places.into_iter().map(|place| place.path).collect();
		}
		if let Some(input) = fields.raw_input {
			self.learn_input(&input, now);
		}
		self.learn_content(fields.content.unwrap_or_default(), folder);
		if let Some(output) = fields.raw_output {
			self.exit = self.exit.or(output["exit_code"].as_i64());
			if self.output.is_empty()
				&& let Some(text) = output["formatted_output"].as_str()
			{
				self.output = text.into();
			}
		}
		let meta = |path: &[&str]| {
			let (first, rest) = path.split_first()?;
			rest.iter()
				.try_fold(meta?.get(*first)?, |value, key| value.get(key))
		};
		if let Some(all) = meta(&["terminal_output", "data"]).and_then(Value::as_str) {
			self.output = all.into();
		}
		if let Some(more) = meta(&["terminal_output_delta", "data"]).and_then(Value::as_str) {
			self.output.push_str(more);
		}
		keep_end(&mut self.output, OUTPUT);
		self.exit = meta(&["terminal_exit", "exit_code"])
			.and_then(Value::as_i64)
			.or(self.exit);
		if self.name == tools::RUN {
			self.kind = ToolKind::Execute;
			self.output = words::unframed(&self.said).to_owned();
		}
		self.compacts |= self.name == "compact"
			|| self.kind == ToolKind::Think && self.title == "Compact conversation"
			|| meta(&["contextCompaction"]).is_some();

		let not_run = meta(&["claudeCode", "nonExecutionKind"]).and_then(Value::as_str);
		self.end = match (self.end, fields.status) {
			(Some(End::Interrupted), _) => self.end,
			(_, Some(ToolCallStatus::Completed)) => Some(End::Well),
			(_, Some(ToolCallStatus::Failed)) => Some(match not_run {
				Some("interrupted" | "cancelled") => End::Interrupted,
				Some(_) => End::Refused,
				None if refused || self.said.starts_with("Permission denied") => End::Refused,
				None => End::Badly,
			}),
			(end, _) => end,
		};
	}

	fn learn_input(&mut self, input: &Value, now: Duration) {
		let command = match &input["command"] {
			Value::String(command) => Some(command.clone()),
			Value::Array(words) => {
				let words: Vec<_> = words.iter().filter_map(Value::as_str).collect();
				Some(words.join(" "))
			}
			_ => None,
		};
		self.behind |= input["run_in_background"] == true;
		if let Some(command) = command.filter(|command| !command.trim().is_empty()) {
			if self.command.is_none() {
				// Until here it was writing it.
				self.since = now;
			}
			self.command = Some(codex::line(&command).unwrap_or(command));
		}
		let what = ["pattern", "query", "url"]
			.iter()
			.find_map(|key| input[*key].as_str());
		if let Some(what) = what {
			self.what = Some(what.into());
		}
	}

	fn learn_content(&mut self, content: Vec<ToolCallContent>, folder: &Folder) {
		let mut changes: Vec<(String, Lines)> = Vec::new();
		let mut erases = Vec::new();
		let mut said = String::new();
		for content in content {
			match content {
				ToolCallContent::Diff(diff) => {
					let path = folder.show(&diff.path);
					let kind = diff.meta.as_ref().and_then(|meta| meta.get("kind"));
					if kind.and_then(Value::as_str) == Some("delete") {
						erases.push(diff.path.clone());
					}
					let old = diff.old_text.as_deref().unwrap_or_default();
					let lines = Lines::between(old, &diff.new_text);
					// Only the first file is shown while it is written.
					if self.end.is_none() && changes.is_empty() {
						self.written = folder.written(&diff.path, old, &diff.new_text);
					}
					// An edit in several places of a file comes in pieces.
					match changes.iter_mut().find(|(changed, _)| *changed == path) {
						Some((_, all)) => *all = all.and(lines),
						None => changes.push((path, lines)),
					}
				}
				ToolCallContent::Content(content) => {
					if let Some(text) = text(&content.content) {
						said.push_str(text);
						said.push('\n');
					}
				}
				_ => {}
			}
		}
		if !changes.is_empty() {
			self.changes = changes;
			self.erases = erases;
		}
		if !said.is_empty() {
			keep_end(&mut said, OUTPUT);
			// One that takes too long is sent there without anybody asking for it.
			self.behind |= said.starts_with("Command running in background with ID");
			self.said = said;
		}
	}

	fn steps(&self, now: Duration, folder: &Folder) -> Drawn {
		let seconds = self
			.until
			.unwrap_or(now)
			.saturating_sub(self.since)
			.as_secs_f32();
		let other = |outcome| Step::Other {
			title: one_line(&self.title),
			outcome,
			seconds,
		};
		let steps = match (self.kind, self.end) {
			(_, Some(End::Refused)) => {
				vec![Step::Stopped {
					line: self.subject(folder),
				}]
			}
			(ToolKind::Edit, None) => {
				let path = match (self.changes.first(), self.paths.first()) {
					(Some((path, _)), _) => path.clone(),
					(None, Some(path)) => folder.show(path),
					(None, None) => return Drawn::Nothing,
				};
				let added = self.changes.first().map_or(0, |(_, lines)| lines.added);
				vec![Step::Writing {
					path,
					added,
					lines: self.written.clone(),
				}]
			}
			(ToolKind::Delete | ToolKind::Move, None) => return Drawn::Nothing,
			(ToolKind::Edit | ToolKind::Delete | ToolKind::Move, Some(End::Well)) => {
				let mut changes = self.changes.clone();
				if changes.is_empty() {
					let paths = self
						.paths
						.iter()
						.map(|path| (folder.show(path), Lines::default()));
					changes.extend(paths);
				}
				if changes.is_empty() {
					return Drawn::Steps(vec![other(self.outcome())]);
				}
				let edit = |(path, lines): (String, Lines)| Step::Edit {
					path,
					added: lines.added,
					removed: lines.removed,
					seconds,
				};
				changes.into_iter().map(edit).collect()
			}
			(ToolKind::Edit | ToolKind::Delete | ToolKind::Move, _) => vec![Step::Other {
				title: self.subject(folder),
				outcome: self.outcome(),
				seconds,
			}],
			_ if self.runs() => vec![match self.tests(folder) {
				Some((passed, failed)) => Step::Tests {
					line: self.line(),
					passed,
					failed,
					seconds,
				},
				None => Step::Command {
					line: self.line(),
					outcome: self.outcome(),
					seconds,
				},
			}],
			(ToolKind::Execute, None) => return Drawn::Nothing,
			(ToolKind::Read | ToolKind::Search, None) => return Drawn::Nothing,
			(ToolKind::Read | ToolKind::Search, _) => return Drawn::Look,
			(ToolKind::Fetch, _) => vec![Step::Web {
				what: self.looks_for(),
				seconds,
			}],
			_ => vec![other(self.outcome())],
		};
		Drawn::Steps(steps)
	}

	/// Codex says of `ls` that it reads and of `rg` that it searches, with a title in its own words.
	fn runs(&self) -> bool {
		self.command.is_some()
			&& match self.kind {
				ToolKind::Execute | ToolKind::Search => true,
				ToolKind::Read => self.paths.is_empty(),
				_ => false,
			}
	}

	/// The counts of a run of tests that came to its end.
	fn tests(&self, folder: &Folder) -> Option<(usize, usize)> {
		let end = self.end?;
		if self.behind || end == End::Interrupted {
			return None;
		}
		let line = self.command.as_deref()?;
		let output = match self.output.trim() {
			"" => &self.said,
			_ => &self.output,
		};
		let exit = self.exit.unwrap_or(i64::from(end != End::Well));
		test_counts(line, &folder.given, exit as i32, output)
	}

	fn outcome(&self) -> Option<Outcome> {
		let end = self.end?;
		let good = self.went_well();
		let text = match end {
			End::Interrupted => String::new(),
			_ if self.command.is_some() => outcome(&self.output, good),
			_ if good => String::new(),
			_ => failure(&self.said),
		};
		Some(Outcome { text, good })
	}

	fn went_well(&self) -> bool {
		self.end == Some(End::Well) && self.exit.unwrap_or_default() == 0
	}

	fn line(&self) -> String {
		one_line(self.command.as_deref().unwrap_or(&self.title))
	}

	fn looks_for(&self) -> String {
		one_line(self.what.as_deref().unwrap_or(&self.title))
	}

	/// What it was going to touch.
	fn subject(&self, folder: &Folder) -> String {
		match (&self.command, self.changes.first(), self.paths.first()) {
			(Some(_), _, _) => self.line(),
			(_, Some((path, _)), _) => path.clone(),
			(_, _, Some(path)) => folder.show(path),
			_ => one_line(&self.title),
		}
	}
}

/// A page that the task itself serves.
fn is_of_the_task(address: &str) -> bool {
	let rest = address
		.strip_prefix("http://")
		.or_else(|| address.strip_prefix("https://"));
	rest.is_some_and(|rest| {
		["localhost", "127.0.0.1", "[::1]"].iter().any(|host| {
			rest.strip_prefix(host)
				.is_some_and(|after| after.is_empty() || after.starts_with([':', '/']))
		})
	})
}

/// What the agent does for itself, which is shown in another way or not worth a line.
fn is_hidden(call: &Call) -> bool {
	const HIDDEN: [&str; 11] = [
		"AskUserQuestion",
		"EnterPlanMode",
		"ExitPlanMode",
		"TodoWrite",
		"TodoRead",
		"TaskCreate",
		"TaskUpdate",
		"TaskList",
		"TaskGet",
		"ToolSearch",
		"request_user_input",
	];
	call.compacts || call.kind == ToolKind::SwitchMode || HIDDEN.contains(&call.name.as_str())
}

/// Whether it comes from an agent that works for the one the person talks to.
fn from_helper(meta: &Option<Meta>) -> bool {
	let helper = meta
		.as_ref()
		.and_then(|meta| meta.get("claudeCode")?.get("parentToolUseId"));
	helper.is_some_and(Value::is_string)
}

fn text(content: &ContentBlock) -> Option<&str> {
	match content {
		ContentBlock::Text(text) => Some(&text.text),
		_ => None,
	}
}

/// Models put a title in bold to each thing they think about.
fn last_thought(thought: &str) -> String {
	let lines = || {
		thought
			.lines()
			.rev()
			.map(str::trim)
			.filter(|line| !line.is_empty())
	};
	let title = lines().find_map(|line| line.strip_prefix("**")?.strip_suffix("**"));
	one_line(title.or_else(|| lines().next()).unwrap_or_default())
}

/// The first line, without the marks of a piece of code around it.
pub(super) fn one_line(text: &str) -> String {
	const LONGEST: usize = 300;
	let text = text.trim();
	let first = text.lines().next().unwrap_or_default();
	let whole = first.len() == text.len();
	let inside = first
		.strip_prefix('`')
		.and_then(|first| first.strip_suffix('`'));
	let first = inside
		.filter(|inside| !inside.contains('`'))
		.unwrap_or(first);
	let mut line: String = without_colours(first).chars().take(LONGEST).collect();
	if !whole || first.chars().count() > LONGEST {
		line.push('…');
	}
	line
}

/// Forgets the start of what is too long.
fn keep_end(text: &mut String, most: usize) {
	// Not each time something arrives, but when there is enough to take away.
	if text.len() > most * 2 {
		let mut start = text.len() - most;
		while !text.is_char_boundary(start) {
			start += 1;
		}
		text.drain(..start);
	}
}

fn round(time: Duration) -> u64 {
	(time + Duration::from_millis(500)).as_secs()
}

/// Counts only while it runs.
#[derive(Default)]
struct Clock {
	before: Duration,
	since: Option<Instant>,
}

impl Clock {
	fn now(&self) -> Duration {
		self.before + self.since.map_or(Duration::ZERO, |since| since.elapsed())
	}

	fn run(&mut self) {
		self.since.get_or_insert_with(Instant::now);
	}

	fn stop(&mut self) {
		self.before = self.now();
		self.since = None;
	}
}

/// Where the agent works.
struct Folder {
	given: PathBuf,
	/// Without links: agents tell paths either way.
	real: PathBuf,
}

impl Folder {
	fn new(folder: &Path) -> Self {
		Self {
			given: folder.to_owned(),
			real: folder.canonicalize().unwrap_or_else(|_| folder.to_owned()),
		}
	}

	/// The path from the folder, or the whole path when it is outside.
	fn show(&self, path: &Path) -> String {
		let inside = path
			.strip_prefix(&self.given)
			.or_else(|_| path.strip_prefix(&self.real));
		match inside {
			Ok(inside) if inside.as_os_str().is_empty() => ".".into(),
			Ok(inside) => inside.to_string_lossy().into_owned(),
			Err(_) => path.to_string_lossy().into_owned(),
		}
	}

	/// The agent can name any file of the computer: only those of the folder are opened.
	fn read(&self, path: &Path) -> Option<(String, String)> {
		const LARGEST: u64 = 2 * 1024 * 1024;
		let real = self.real.join(path).canonicalize().ok()?;
		let about = fs::metadata(&real).ok()?;
		if !real.starts_with(&self.real) || !about.is_file() || about.len() > LARGEST {
			return None;
		}
		Some((self.show(&real), fs::read_to_string(&real).ok()?))
	}

	/// The last lines that an edit writes, numbered as they are in the file. None when it is not known
	/// where in the file they go.
	fn written(&self, path: &Path, old: &str, new: &str) -> Vec<(u32, CodeText)> {
		const SHOWN: usize = 5;
		let (whole, before) = if old.is_empty() {
			(new.to_owned(), 0)
		} else {
			let Some((_, text)) = self.read(path) else {
				return Vec::new();
			};
			// Before it is written the file has the old words, and after it the new ones, which can
			// have the old ones inside.
			let written = text.find(new).filter(|_| new.contains(old));
			let (at, whole) = match (written, text.find(old), text.find(new)) {
				(Some(at), _, _) | (None, None, Some(at)) => (at, None),
				(None, Some(at), _) => (at, Some(text.replacen(old, new, 1))),
				(None, None, None) => return Vec::new(),
			};
			let before = text[..at].matches('\n').count();
			(whole.unwrap_or(text), before)
		};
		let part = Lines::new_part(old, new);
		let first = before + part.end.saturating_sub(SHOWN).max(part.start);
		let last = before + part.end;
		let name = self.show(path);
		let syntax = Syntax::of_file(&name, &whole, None);
		let pieces = syntax.map_or_else(Vec::new, |it| it.pieces(&whole, 0..whole.len()));
		let mut pieces = Pieces::new(&pieces);
		let mut start = 0;
		let mut lines = Vec::new();
		for (at, line) in whole.split_inclusive('\n').enumerate().take(last) {
			let code = pieces.line(&whole, start..start + line_without_end(line).len());
			start += line.len();
			if at >= first {
				lines.push((at as u32 + 1, code));
			}
		}
		lines
	}

	fn line(&self, path: &Path, number: u32) -> Option<CodeLine> {
		let (path, text) = self.read(path)?;
		let code = text.lines().nth(number.checked_sub(1)? as usize)?;
		Some(code_line(path, number, code))
	}

	/// The first line that a change touches.
	fn changed_line(&self, diff: &Diff) -> Option<CodeLine> {
		let old = diff.old_text.as_deref().filter(|old| !old.is_empty())?;
		let (path, text) = self.read(&diff.path)?;
		let before = text[..text.find(old)?].matches('\n').count();
		let same = old
			.lines()
			.zip(diff.new_text.lines())
			.take_while(|(a, b)| a == b)
			.count();
		let number = before + same;
		let code = text.lines().nth(number)?;
		Some(code_line(path, number as u32 + 1, code))
	}
}

fn code_line(path: String, number: u32, code: &str) -> CodeLine {
	let code = CodeText {
		text: code.into(),
		spans: Vec::new(),
	};
	CodeLine { path, number, code }
}

#[cfg(test)]
mod tests {
	use std::fs;

	use agent_client_protocol_schema::v1::SessionUpdate;
	use serde_json::{Value, json};

	use super::*;

	fn hear(story: &mut Story, update: Value) {
		story.hear(serde_json::from_value::<SessionUpdate>(update).unwrap());
	}

	fn steps(story: &Story) -> Vec<Step> {
		let entries = story.conversation.entries.iter();
		entries
			.filter_map(|entry| match &**entry {
				Entry::Work(work) => Some(work.steps.clone()),
				_ => None,
			})
			.flatten()
			.collect()
	}

	#[test]
	fn an_edit_is_seen_while_it_is_written() {
		let folder = tempfile::tempdir().unwrap();
		let file = folder.path().join("a.ts");
		fs::write(&file, "one\ntwo\nthree\n").unwrap();
		let mut story = Story::new(folder.path(), Arc::default());
		story.begin_turn();
		let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit",
			"kind": "edit", "status": "pending", "locations": [{ "path": file }] });
		hear(&mut story, call);
		assert!(
			matches!(&steps(&story)[..], [Step::Writing { added: 0, lines, .. }] if lines.is_empty())
		);
		let diff = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e1",
			"content": [{ "type": "diff", "path": file, "oldText": "two", "newText": "two\nmore\nless" }] });
		hear(&mut story, diff);
		let [
			Step::Writing {
				path,
				added: 2,
				lines,
			},
		] = &steps(&story)[..]
		else {
			panic!("{:?}", steps(&story));
		};
		assert_eq!(path, "a.ts");
		let written: Vec<_> = lines.iter().map(|(at, code)| (*at, &*code.text)).collect();
		assert_eq!(written, [(3, "more"), (4, "less")]);
		// The same once the file already has it.
		fs::write(&file, "one\ntwo\nmore\nless\nthree\n").unwrap();
		let again = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e1",
			"content": [{ "type": "diff", "path": file, "oldText": "two", "newText": "two\nmore\nless" }] });
		hear(&mut story, again);
		assert!(matches!(&steps(&story)[..], [Step::Writing { lines, .. }] if lines[0].0 == 3));
		let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed" });
		hear(&mut story, done);
		assert!(matches!(&steps(&story)[..], [Step::Edit { added: 2, .. }]));
	}

	#[test]
	fn an_edit_that_the_turn_left_is_not_being_written() {
		let folder = tempfile::tempdir().unwrap();
		let mut story = Story::new(folder.path(), Arc::default());
		story.begin_turn();
		let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit a.ts",
			"kind": "edit", "locations": [{ "path": folder.path().join("a.ts") }] });
		hear(&mut story, call);
		story.end_turn();
		assert!(matches!(&steps(&story)[..], [Step::Other { .. }]));
	}

	#[test]
	fn tests_are_counted_and_what_does_not_count_them_stays_a_command() {
		let folder = tempfile::tempdir().unwrap();
		let mut story = Story::new(folder.path(), Arc::default());
		story.begin_turn();
		let mut run = |id: &str, line: &str, code: i32, said: &str| {
			let call = json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": line,
				"kind": "execute", "rawInput": { "command": line } });
			hear(&mut story, call);
			let status = if code == 0 { "completed" } else { "failed" };
			let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status,
				"_meta": { "terminal_output": { "data": said }, "terminal_exit": { "exit_code": code } } });
			hear(&mut story, done);
		};
		run(
			"1",
			"npm test",
			1,
			"Tests:       1 failed, 11 passed, 12 total",
		);
		run("2", "npm test", 1, "error: Cannot find module");
		run(
			"3",
			"cat results.txt",
			0,
			"Tests:       12 passed, 12 total",
		);
		let steps = steps(&story);
		assert!(matches!(
			steps[0],
			Step::Tests {
				passed: 11,
				failed: 1,
				..
			}
		));
		assert!(matches!(steps[1], Step::Command { .. }));
		assert!(matches!(steps[2], Step::Command { .. }));
	}

	#[test]
	fn what_it_looked_at_is_told_once_it_has() {
		let folder = tempfile::tempdir().unwrap();
		let mut story = Story::new(folder.path(), Arc::default());
		story.begin_turn();
		let read = |id: &str, path: &str, status: &str| {
			json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Read", "kind": "read",
				"status": status, "locations": [{ "path": folder.path().join(path) }] })
		};
		let page = |id: &str, url: &str| {
			json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Fetch", "kind": "fetch",
				"status": "completed", "rawInput": { "url": url } })
		};
		hear(&mut story, read("1", "out/a.pdf", "completed"));
		hear(&mut story, read("2", "src/a.rs", "completed"));
		hear(&mut story, read("3", "b.png", "failed"));
		hear(&mut story, page("4", "http://localhost:5173/receta"));
		hear(&mut story, page("5", "https://localhost.example.com/a.png"));
		let opened: Vec<_> = story
			.take_opened()
			.into_iter()
			.map(|(_, name)| name)
			.collect();
		assert_eq!(opened, ["out/a.pdf", "http://localhost:5173/receta"]);
	}
}
