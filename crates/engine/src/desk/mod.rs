//! A task at work: its copy of the project, the wall around it, and what runs inside: the session of
//! its agent and its terminals.
//!
//! The first that needs it, a message for the agent or a terminal, brings the copy and puts the wall
//! up, and each step that fails leaves who waited for it stopped with its [`Halt`]. Nothing of a task
//! ever runs without its wall, which stays up until the task or Astreo is closed. It is only one, but
//! for the projects of others, which have [`apart`] another for all that is not the agent.

mod apart;
mod bring;
mod call;
mod caps;
mod duty;
mod facts;
mod finish;
mod guard;
mod nest;
mod project_terminals;
mod remember;
mod results;
mod round;
mod script;
mod shell;
mod terminals;
#[cfg(test)]
pub(crate) mod tests;
mod trial;
mod visit;

use std::{
	collections::HashMap,
	convert::Infallible,
	fs, io, mem,
	path::{Path, PathBuf},
	process::Command,
	sync::{Arc, mpsc},
	thread::{self, JoinHandle},
	time::SystemTime,
};

pub(crate) use apart::packages;
use apart::{Runner, Walls};

pub(crate) use bring::{APART, Brought, own_hosts, private_folder};
use bring::{Folders, Job, bring, raise};
use call::{Call, Overheard};
use facts::{HandedIn, Planner};
use finish::Finish;
use guard::{Guard, Scene};
use round::Rounds;
use serde::{Deserialize, Serialize};
use terminals::Held;
pub use visit::Visiting;
use visit::{Visit, Visits};

use crate::{
	Agent, Cap, Changes, Conversation, Duty, Entry, Failure, GitError, Need, Origin, ProjectId,
	QuestionId, Ready, Repository, StoreError, Task, TaskId, TaskState, Update, Watching, WorkCopy,
	Written,
	agent::{
		Account, AdapterError, Ask, AskKind, Attachment, Doing, FindError, Live, Mode, Model, Now,
		Quota, Session, Spent, Start, Told, Trouble, Unsent,
	},
	audit::What,
	board::places,
	engine::State,
	keys::TaskKeys,
	others,
	sandbox::{Enclosure, HostRule, WallError},
	tools::Server,
};

/// How the agent of a task is right now: what its conversation does not say.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Desk {
	pub now: Now,
	/// How to draw the open question of the conversation, while the agent waits for its answer.
	pub ask: Option<Ask>,
	pub mode: Mode,
	/// The id of the one in use. Its name is in the conversation.
	pub model: Option<Arc<str>>,
	/// Empty until the agent has started once.
	pub models: Arc<[Model]>,
	/// How many messages the agent has not received.
	pub unsent: usize,
	/// Why it did not start. It is tried again with the next message, or with a retry.
	pub halt: Option<Halt>,
	/// It starts when another task ends: the person says how many work at once.
	pub waits: bool,
	/// The agent that is looking at the task.
	#[serde(default)]
	pub visit: Option<Visiting>,
	/// Others were looking at it when Astreo was closed, and have not ended.
	#[serde(default)]
	pub is_half_seen: bool,
}

impl Default for Desk {
	fn default() -> Self {
		Self {
			now: Now::Gone { trouble: None },
			ask: None,
			mode: Mode::default(),
			model: None,
			models: Arc::default(),
			unsent: 0,
			halt: None,
			waits: false,
			visit: None,
			is_half_seen: false,
		}
	}
}

/// What a task needs to start and is not there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Halt {
	/// Its copy of the project could not be made, or found.
	Copy(GitError),
	/// The agent is not in this computer, or is not one that Astreo can work with.
	Agent(FindError),
	Adapter(AdapterError),
	/// It only works with a shell, and it has none in a project of others.
	NeedsShell,
	/// The wall did not go up, and without it nothing runs.
	Wall(WallError),
	/// The system gave no terminal, or its program did not start.
	Terminal(#[serde(with = "crate::link::kind")] io::ErrorKind),
	/// It, or its account, spent or failed as much as the person lets it.
	Cap(Cap),
}

/// What a task has to remember to go on another day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
	copy: Option<WorkCopy>,
	session: Option<Arc<str>>,
	mode: Mode,
	model: Option<Arc<str>>,
	/// What the copy is made from.
	base: Option<crate::Start>,
	/// What the person said and the agent has not received.
	#[serde(rename = "waiting")]
	unsent: Vec<Unsent>,
	/// What stopped it with something to go on with.
	cap: Option<Cap>,
	/// Its last turn was cut before its end.
	unfinished: bool,
	/// What it had spent when the person last let it go on past its cap.
	tokens_from: u64,
	rounds: Rounds,
	/// The agents that the person called and have not come.
	calls: Vec<Call>,
	/// What the ones that came said, until the one that writes has it.
	overheard: Vec<Overheard>,
	#[serde(flatten, skip_serializing)]
	old: Old,
}

/// What was not received, as it was kept before: how many of the last messages of the person, without
/// those that were only said to others, and the answers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Old {
	unsent: usize,
	answers: Vec<(QuestionId, String)>,
	aside: Vec<Written>,
}

impl Kept {
	/// Takes what was kept before. `said` gives the conversation of the task, if it is needed.
	pub(crate) fn renew<E>(
		&mut self,
		said: impl FnOnce() -> Result<Conversation, E>,
	) -> Result<(), E> {
		let old = mem::take(&mut self.old);
		if old.unsent > 0 {
			let conversation = said()?;
			let messages = conversation.entries.iter().rev();
			let mut messages: Vec<_> = messages
				.filter_map(|entry| match &**entry {
					Entry::Person { text } if !old.aside.contains(text) => Some(text.clone()),
					_ => None,
				})
				.take(old.unsent)
				.map(Unsent::Said)
				.collect();
			messages.reverse();
			self.unsent.extend(messages);
		}
		let answers = old.answers.into_iter();
		(self.unsent).extend(answers.map(|(question, said)| Unsent::Answer(question, said)));
		Ok(())
	}
}

/// The places of the tasks that were opened, or had something said to them.
#[derive(Default)]
pub(crate) struct Places {
	/// Without it nothing starts: what is said only goes to the conversation.
	pub(crate) tools: Option<Tools>,
	pub(crate) of: HashMap<TaskId, Place>,
	projects: project_terminals::ProjectPlaces,
	/// An agent of the market that the person wants to see at work, and the task it looks at.
	trial: Option<(TaskId, Visit)>,
	turns: u64,
	sessions: u64,
	/// Which opening of Astreo this is, for what it leaves if it dies.
	opening: String,
	/// What is still ending, which goes before the engine does.
	ending: Vec<JoinHandle<()>>,
}

impl Places {
	/// `data` is the folder of Astreo.
	pub(crate) fn new(data: &Path) -> Self {
		#[cfg(target_os = "macos")]
		if !cfg!(test) {
			let data = data.to_owned();
			thread::spawn(move || bring::find_tools(&data));
		}
		let opening = visit::this_opening();
		let (visits, now) = (data.join(nest::VISITS), opening.clone());
		thread::spawn(move || nest::sweep(&visits, now.as_ref()));
		Self {
			tools: Some(Tools {
				data: data.to_owned(),
				raise,
				bring,
			}),
			opening,
			..Self::default()
		}
	}

	pub(crate) fn desk(&self, task: TaskId) -> Option<&Desk> {
		self.of.get(&task).map(|place| &*place.desk)
	}

	/// Ending what is behind a wall takes a moment, which nobody has to wait for.
	fn end(&mut self, ending: impl FnOnce() + Send + 'static) {
		self.ending.retain(|thread| !thread.is_finished());
		self.ending.push(thread::spawn(ending));
	}
}

pub(crate) struct CopyAt {
	pub project: PathBuf,
	/// The folder of Astreo.
	pub data: PathBuf,
	pub copy: WorkCopy,
}

pub(crate) struct Tools {
	pub(crate) data: PathBuf,
	raise: fn(&Job) -> Result<Walls, Halt>,
	bring: fn(&Job) -> Result<Brought, Halt>,
}

pub(crate) struct Place {
	/// Which rise of the wall this is: what an older one finds out is for nobody. It is 0 when there is
	/// none.
	rise: u64,
	wall: Barrier,
	/// Its copy is coming, also for a rise that is over: another would make a second one.
	copying: bool,
	/// Says when the last that goes [`in_turn`](Self::in_turn) has ended.
	last: Option<mpsc::Receiver<Infallible>>,
	/// The same for the start of the agent.
	turn: u64,
	stage: Stage,
	/// The ones its agent has in a project of others.
	tools: Option<Server>,
	/// What the agent has spent that is already noted in the task.
	noted: Spent,
	/// The tokens of the task since its first day.
	spent: u64,
	/// What its session last said of the account.
	quota: Option<Quota>,
	/// Why its session is on hold.
	cap: Option<Cap>,
	terminals: Vec<Held>,
	waiting: Vec<Waiting>,
	watch: Watch,
	/// What it changed could not be read the last time, and the person was told.
	is_blind: bool,
	guard: Guard,
	/// What the session was last told that it does.
	duty: Duty,
	handed: HandedIn,
	finish: Finish,
	results: results::Results,
	visits: Visits,
	/// What its wall gives it while it is up.
	keys: Option<Arc<TaskKeys>>,
	desk: Arc<Desk>,
	pub(crate) kept: Kept,
	/// What of it is in the database.
	pub(crate) saved: Kept,
}

/// What waits for the wall, and is neither the agent nor a terminal. It gets [`Walls::code`].
type Waiting = Box<dyn FnOnce(&mut State, Result<Arc<Enclosure>, Halt>) + Send>;

enum Stage {
	Off,
	/// Until there is a place for it.
	Waiting,
	Starting,
	On(Session),
}

#[derive(Default)]
enum Barrier {
	#[default]
	Down,
	Rising,
	/// Who starts something behind it has it only for that moment, so that the task can end it. The web
	/// keeps it, and is left before the place is.
	Up(Walls),
}

impl Place {
	/// How its agent is right now.
	pub(crate) fn desk(&self) -> &Desk {
		&self.desk
	}

	fn spent_since(&self) -> u64 {
		self.spent.saturating_sub(self.kept.tokens_from)
	}

	/// What puts up a wall or ends one, so that it waits for the ones before: what ends takes away
	/// folders that the next one uses.
	fn in_turn<T>(
		&mut self,
		job: impl FnOnce() -> T + Send + 'static,
	) -> impl FnOnce() -> T + Send + 'static {
		let (ends, ended) = mpsc::channel();
		let before = self.last.replace(ended);
		move || {
			// It tells by going away, also if the job fails.
			let _ends = ends;
			if let Some(before) = before {
				_ = before.recv();
			}
			job()
		}
	}

	/// Leaves the place with nothing running. What is given ends it, and waits until it has ended: the
	/// agent and the terminals are asked to, and then the wall ends all that is left.
	fn leave(&mut self) -> impl FnOnce() + Send + use<> {
		self.rise = 0;
		self.turn = 0;
		self.keys = None;
		self.watch = Watch::Off;
		self.finish.leave();
		self.waiting.clear();
		let wall = mem::replace(&mut self.wall, Barrier::Down);
		let stage = mem::replace(&mut self.stage, Stage::Off);
		let tools = self.tools.take();
		let terminals = mem::take(&mut self.terminals);
		let visit = self.visits.leave();
		move || {
			visit();
			drop(stage);
			drop(tools);
			terminals::end(terminals.into_iter().map(|held| held.shown.stage).collect());
			if let Barrier::Up(walls) = wall {
				walls.fall();
			}
		}
	}
}

enum Watch {
	Off,
	Starting,
	/// It looks for as long as this is here.
	On(Watching),
}

impl State {
	/// The place of an open task, with what is known of it from other days.
	fn place(&mut self, task: TaskId) -> Option<&mut Place> {
		self.data.world.task(task)?;
		if !self.places.of.contains_key(&task) {
			let spent = (self.store.as_ref()).map_or(Ok(0), |store| store.tokens_of(task));
			let stored = self.stored_place(task).and_then(|kept| Ok((kept, spent?)));
			let (kept, spent) = match stored {
				Ok(stored) => stored,
				Err(error) => {
					self.tell(Update::Failed(error.into()));
					return None;
				}
			};
			let desk = Desk {
				mode: kept.mode,
				model: kept.model.clone(),
				unsent: kept.unsent.len(),
				halt: kept.cap.clone().map(Halt::Cap),
				is_half_seen: kept.rounds.was_cut(),
				..Desk::default()
			};
			let place = Place {
				rise: 0,
				wall: Barrier::Down,
				copying: false,
				last: None,
				turn: 0,
				stage: Stage::Off,
				tools: None,
				results: results::Results::default(),
				noted: Spent::default(),
				spent,
				quota: None,
				cap: None,
				terminals: Vec::new(),
				waiting: Vec::new(),
				watch: Watch::Off,
				is_blind: false,
				guard: Guard::default(),
				duty: Duty::default(),
				handed: HandedIn::default(),
				finish: Finish::default(),
				visits: Visits::default(),
				keys: None,
				desk: Arc::new(desk),
				saved: kept.clone(),
				kept,
			};
			self.places.of.insert(task, place);
			self.forget_calls(task);
		}
		self.places.of.get_mut(&task)
	}

	/// Where the copy of a task is, if it has one.
	pub(crate) fn copy_at(&mut self, task: TaskId) -> Option<CopyAt> {
		let data = self.places.tools.as_ref()?.data.clone();
		let project = self.data.world.task(task)?.project;
		let project = self.data.world.project(project)?.path.clone();
		let copy = self.place(task)?.kept.copy.clone()?;
		Some(CopyAt {
			project,
			data,
			copy,
		})
	}

	#[cfg(test)]
	pub(crate) fn put_copy(&mut self, task: TaskId, copy: WorkCopy) {
		if let Some(place) = self.place(task) {
			place.kept.copy = Some(copy);
		}
	}

	/// The same, but not while the agent is writing in it.
	pub(crate) fn resting_copy(&mut self, task: TaskId) -> Option<CopyAt> {
		let at = self.copy_at(task)?;
		let now = &self.places.of.get(&task)?.desk.now;
		matches!(now, Now::Idle { .. } | Now::Gone { .. }).then_some(at)
	}

	/// The task is on screen: what it changed is looked at from now on.
	pub(crate) fn open_place(&mut self, task: TaskId) {
		if self.places.tools.is_none() {
			return;
		}
		if let Some(place) = self.place(task) {
			let desk = place.desk.clone();
			self.tell(Update::Desk(task, desk));
			self.tell_terminals(task);
			self.watch(task);
		}
	}

	/// Who looks at the copy of a task, while someone does.
	pub(crate) fn watching(&self, task: TaskId) -> Option<&Watching> {
		match &self.places.of.get(&task)?.watch {
			Watch::On(watching) => Some(watching),
			Watch::Off | Watch::Starting => None,
		}
	}

	pub(crate) fn copy_folder(&self, task: TaskId) -> Option<&Path> {
		let copy = self.places.of.get(&task)?.kept.copy.as_ref()?;
		Some(&copy.folder)
	}

	/// Gives what the person says to the agent, which adds it to the conversation. False if it is not
	/// at work.
	pub(crate) fn say_at_work(&mut self, task: TaskId, text: &Written) -> bool {
		if !matches!(self.places.of.get(&task), Some(place) if matches!(place.stage, Stage::On(_)))
		{
			return false;
		}
		let duty = self.duty_for(task);
		self.serve(task, duty);
		let source = self.source_of(task, text);
		let voice = self.voice_of(task, text);
		let aside = self.tell_overheard(task);
		let Some(Stage::On(session)) = self.places.of.get(&task).map(|place| &place.stage) else {
			return false;
		};
		session.say(Told {
			written: text.clone(),
			source,
			attachments: Vec::new(),
			voice,
			aside,
		});
		// Until it says that it took it, which it may not have time to.
		if let Some(place) = self.places.of.get_mut(&task) {
			place.kept.unsent.push(Unsent::Said(text.clone()));
		}
		self.expect_hand_ins(task);
		self.lift_cap(task);
		true
	}

	/// The folder where its agent works, once it has a copy of its own.
	pub(crate) fn folder_of_copy(&mut self, task: TaskId) -> Option<PathBuf> {
		let copy = self.place(task)?.kept.copy.as_ref()?;
		Some(copy.folder.clone())
	}

	/// Starts the agent of a task for a message that is already in its conversation.
	pub(crate) fn start_agent(&mut self, task: TaskId, said: Written) {
		if self.places.tools.is_none() {
			return;
		}
		if let Some(place) = self.place(task) {
			place.kept.unsent.push(Unsent::Said(said));
			self.start(task);
		}
	}

	/// Starts the agent of a new task for its first message, in a copy made from `base`.
	pub(crate) fn start_agent_from(
		&mut self,
		task: TaskId,
		base: crate::Start,
		model: Option<Arc<str>>,
	) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.kept.base = Some(base);
		place.kept.model.clone_from(&model);
		self.show_desk(task, |desk| desk.model = model);
		let first = self.data.conversations.get(&task);
		let first = first.and_then(|it| match &**it.entries.last()? {
			Entry::Person { text } => Some(text.clone()),
			_ => None,
		});
		let Some(first) = first else {
			return;
		};
		if self.call(task, &first) {
			self.next_visit(task);
		} else {
			self.start_agent(task, first);
		}
	}

	/// Gives an answer to the agent, which writes it in the conversation. False if it is not at work.
	pub(crate) fn answer_at_work(
		&mut self,
		task: TaskId,
		question: QuestionId,
		text: &str,
	) -> bool {
		let Some(Stage::On(session)) = self.places.of.get(&task).map(|place| &place.stage) else {
			return false;
		};
		session.answer(question, vec![text.to_owned()]);
		self.note_answer(task, question, text);
		self.expect_hand_ins(task);
		self.lift_cap(task);
		true
	}

	/// Starts the agent of a task for an answer that is already in its conversation.
	pub(crate) fn start_agent_with(&mut self, task: TaskId, question: QuestionId, text: String) {
		if self.places.tools.is_none() {
			return;
		}
		if let Some(place) = self.place(task) {
			place.kept.unsent.push(Unsent::Answer(question, text));
			self.start(task);
		}
	}

	pub(crate) fn stop_agent(&mut self, task: TaskId) {
		let was_looking = (self.places.of.get(&task))
			.is_some_and(|place| place.finish.is_busy() || place.visits.is_on());
		self.expect_nothing(task);
		if was_looking {
			if self.set_ready(task) {
				self.tell_conversation(task);
			}
			self.follow_agent(task);
		}
		match self.places.of.get(&task).map(|place| &place.stage) {
			Some(Stage::On(session)) => session.stop(),
			Some(Stage::Starting | Stage::Waiting) => {
				if let Some(place) = self.places.of.get_mut(&task) {
					place.turn = 0;
					place.stage = Stage::Off;
				}
				self.show_desk(task, |desk| {
					desk.now = Now::Gone { trouble: None };
					desk.waits = false;
				});
				self.set_state(task, TaskState::Paused);
			}
			Some(Stage::Off) | None => {}
		}
	}

	/// Goes on after something that was in the way.
	pub(crate) fn retry_agent(&mut self, task: TaskId) {
		// It is not left as it is any more.
		if (self.places.of.get(&task)).is_some_and(|place| place.finish.is_quiet()) {
			self.expect_hand_ins(task);
		}
		match self
			.places
			.of
			.get(&task)
			.map(|place| (&place.stage, &place.cap))
		{
			Some((Stage::On(_), Some(_))) => self.lift_cap(task),
			Some((Stage::On(session), None)) => session.retry(),
			_ => {
				if self.load_conversation(task) {
					self.start(task);
				}
			}
		}
	}

	/// Goes on with the tasks that were waiting for the person to sign in.
	pub(crate) fn start_signed_out(&mut self, agent: Agent) {
		self.forget_account(agent);
		let waiting = |place: &Place| {
			matches!(
				place.desk.now,
				Now::Idle {
					trouble: Some(Trouble::SignedOut)
				} | Now::Gone {
					trouble: Some(Trouble::SignedOut)
				}
			)
		};
		let tasks: Vec<_> = (self.places.of.iter())
			.filter(|(_, place)| waiting(place))
			.map(|(task, _)| *task)
			.collect();
		for task in tasks {
			if self
				.data
				.world
				.task(task)
				.is_some_and(|known| known.agent == agent)
			{
				self.retry_agent(task);
			}
		}
		self.retry_signed_out_bots(agent);
	}

	/// Goes on with the tasks of a project that had nothing to make a copy of.
	pub(crate) fn start_without_git(&mut self, project: ProjectId) {
		let waiting = |place: &Place| {
			matches!(
				place.desk.halt,
				Some(Halt::Copy(GitError::NotARepository | GitError::NoCommits))
			)
		};
		let tasks: Vec<_> = (self.places.of.iter())
			.filter(|(_, place)| waiting(place))
			.map(|(task, _)| *task)
			.collect();
		for task in tasks {
			if (self.data.world.task(task)).is_some_and(|known| known.project == project) {
				self.retry_agent(task);
			}
		}
	}

	pub(crate) fn set_agent_mode(&mut self, task: TaskId, mode: Mode) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.kept.mode = mode;
		if let Stage::On(session) = &place.stage {
			session.set_mode(mode);
		}
		self.show_desk(task, |desk| desk.mode = mode);
	}

	pub(crate) fn set_agent_model(&mut self, task: TaskId, model: Arc<str>) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.kept.model = Some(model.clone());
		if let Stage::On(session) = &place.stage {
			session.set_model(model.clone());
		}
		self.show_desk(task, |desk| desk.model = Some(model));
	}

	/// Ends what runs in a task and stops looking at its copy, which stays where it is.
	pub(crate) fn leave_place(&mut self, task: TaskId) {
		self.leave_trial_of(task);
		// What the code of others left in its box lives only as long as the task is open.
		let apart = (self.places.tools.as_ref())
			.map(|tools| Folders::new(tools.data.clone(), task).apart)
			.filter(|_| self.is_of_others(task));
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let had_terminals = !place.terminals.is_empty();
		let ending = place.leave();
		let ending = place.in_turn(move || {
			ending();
			if let Some(apart) = apart {
				_ = fs::remove_dir_all(apart);
			}
		});
		self.places.end(ending);
		self.forget_asked_keys(task);
		if had_terminals {
			self.tell_terminals(task);
		}
		self.show_desk(task, |desk| {
			desk.now = Now::Gone { trouble: None };
			desk.ask = None;
			desk.waits = false;
			desk.visit = None;
		});
		self.forget_calls(task);
		let state = self.data.world.task(task).map(|task| &task.state);
		if matches!(state, Some(TaskState::Working { .. })) {
			self.set_state(task, TaskState::Paused);
		}
	}

	/// The copy of a task, also when it is closed.
	pub(crate) fn copy_of(&self, task: TaskId) -> Result<Option<WorkCopy>, StoreError> {
		Ok(match self.places.of.get(&task) {
			Some(place) => place.kept.copy.clone(),
			None => self.stored_place(task)?.copy,
		})
	}

	pub(crate) fn forget_place(&mut self, task: TaskId) {
		self.leave_place(task);
		self.places.of.remove(&task);
		if let Some(tools) = &self.places.tools {
			let previews = tools
				.data
				.join(crate::previews::FOLDER)
				.join(task.0.to_string());
			self.places.end(move || _ = fs::remove_dir_all(previews));
		}
		self.forget_pull(task);
	}

	/// Waits until nothing of any task runs.
	pub(crate) fn leave_places(&mut self) {
		self.leave_all_project_terminals();
		if let Some((_, visit)) = self.places.trial.take() {
			self.places.end(visit.leave());
		}
		for (_, mut place) in self.places.of.drain() {
			self.places.ending.push(thread::spawn(place.leave()));
		}
		for thread in self.places.ending.drain(..) {
			// One that failed has ended too.
			_ = thread.join();
		}
	}

	fn start(&mut self, task: TaskId) {
		if self.places.tools.is_none() {
			return;
		}
		let turn = self.places.turns + 1;
		let Some(place) = self.place(task) else {
			return;
		};
		if !matches!(place.stage, Stage::Off | Stage::Waiting) {
			return;
		}
		if let Some(cap) = self.account_cap(task) {
			return self.keep_from_starting(task, cap);
		}
		self.lift_cap(task);
		// From here on it wants a place, and the first that wanted one has it.
		let doing = String::new();
		self.set_state(task, TaskState::Working { doing });
		self.expect_hand_ins(task);
		let fits = self.running().contains(&task);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if fits {
			place.stage = Stage::Starting;
			place.turn = turn;
			self.places.turns = turn;
		} else {
			place.stage = Stage::Waiting;
		}
		self.show_desk(task, |desk| {
			desk.now = if fits {
				Now::Starting
			} else {
				Now::Gone { trouble: None }
			};
			desk.ask = None;
			desk.halt = None;
			desk.waits = !fits;
			desk.is_half_seen = false;
		});
		if !fits {
			return;
		}
		self.raise_wall(task);
		self.bring_agent(task);
	}

	fn running(&self) -> Vec<TaskId> {
		places(&self.data.world, self.settings.tasks_at_once).running
	}

	/// Starts the tasks that waited for a place and have one now.
	pub(crate) fn start_waiting(&mut self) {
		let waits = |place: &Place| matches!(place.stage, Stage::Waiting);
		if !self.places.of.values().any(waits) {
			return;
		}
		for task in self.running() {
			if self.places.of.get(&task).is_some_and(waits) {
				self.start(task);
			}
		}
	}

	/// Does `then` with the wall of the task when it is up, or with what was in the way. It is not done
	/// if the place is left before.
	pub(crate) fn with_wall(
		&mut self,
		task: TaskId,
		then: impl FnOnce(&mut State, Result<Arc<Enclosure>, Halt>) + Send + 'static,
	) {
		let Some(place) = self.place(task) else {
			return;
		};
		place.waiting.push(Box::new(then));
		self.raise_wall(task);
		self.give_wall(task);
	}

	/// Does nothing while the wall is not up.
	fn give_wall(&mut self, task: TaskId) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let Barrier::Up(walls) = &place.wall else {
			return;
		};
		let wall = walls.code.clone();
		for then in mem::take(&mut place.waiting) {
			then(self, Ok(wall.clone()));
		}
	}

	/// Whether a task is getting its first copy, which nobody knows yet that is of it.
	pub(crate) fn is_making_copies(&self) -> bool {
		let mut places = self.places.of.values();
		places.any(|place| matches!(place.wall, Barrier::Rising) && place.kept.copy.is_none())
	}

	/// Brings the copy of the task and puts its wall up, if it is not there nor coming. What waits for
	/// it starts then.
	fn raise_wall(&mut self, task: TaskId) {
		let Some(data) = self.places.tools.as_ref().map(|tools| tools.data.clone()) else {
			return;
		};
		let Some((project, title)) = self.data.world.task(task).and_then(|task| {
			let project = self.data.world.project(task.project)?;
			Some((project.path.clone(), task.title.clone()))
		}) else {
			return;
		};
		let rise = self.places.turns + 1;
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if !matches!(place.wall, Barrier::Down) {
			return;
		}
		place.wall = Barrier::Rising;
		place.rise = rise;
		self.places.turns = rise;
		if mem::replace(&mut place.copying, true) {
			return;
		}
		let known = place.kept.copy.clone();
		let base = (place.kept.base.clone()).unwrap_or(crate::Start::CheckedOut);
		// In one of others only its main branch is here, as it was the last time it was brought.
		let theirs = self.theirs_of(task).map(|it| it.default_branch.clone());
		let theirs = theirs.filter(|_| known.is_none());
		let base = theirs
			.as_ref()
			.map_or(base, |_| crate::Start::DefaultBranch);
		let folders = Folders::new(data, task);
		let copies = folders.copies.clone();
		self.work(
			"copy",
			move || {
				if let Some(branch) = theirs {
					others::refresh(&project, &branch);
				}
				bring::copy(&project, &copies, &title, base, known)
			},
			move |state, copy| state.copied(task, folders, copy),
		);
	}

	fn copied(&mut self, task: TaskId, folders: Folders, copy: Result<WorkCopy, GitError>) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if let (Ok(copy), None) = (&copy, &place.kept.copy) {
			// Closed or not, the next start goes on with it.
			place.kept.copy = Some(copy.clone());
		}
		place.copying = false;
		if !matches!(place.wall, Barrier::Rising) {
			return;
		}
		let rise = place.rise;
		let copy = match copy {
			Ok(copy) => copy,
			Err(error) => return self.no_wall(task, Halt::Copy(error)),
		};
		place.kept.copy = Some(copy.clone());
		let Some(known) = self.data.world.task(task) else {
			return;
		};
		let agent = known.agent;
		if known.branch.as_ref() != Some(&copy.branch) {
			let branch = copy.branch.clone();
			self.change_task(task, |task| task.branch = Some(branch));
		}
		self.watch(task);
		let others = self.is_of_others(task);
		if others && !Origin::Others.takes(agent) {
			return self.no_wall(task, Halt::NeedsShell);
		}
		let keys = (!others).then(|| Arc::new(self.task_keys(task, agent)));
		let packages = self.packages(task, &copy);
		if let Some(place) = self.places.of.get_mut(&task) {
			place.keys.clone_from(&keys);
		}
		let job = Job {
			agent,
			copy,
			folders,
			keys,
			others,
			packages,
			objects: None,
		};
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.of.get_mut(&task)) else {
			return;
		};
		let raise = tools.raise;
		let raise = place.in_turn(move || raise(&job));
		self.work("wall", raise, move |state, raised| {
			state.raised(task, rise, raised)
		});
	}

	/// The code of the task is of people that the person does not answer for.
	pub(crate) fn is_of_others(&self, task: TaskId) -> bool {
		let project = self.data.world.task(task).map(|task| task.project);
		let project = project.and_then(|project| self.data.world.project(project));
		project.is_some_and(|project| project.origin == Origin::Others)
	}

	/// The registries that the person lets the code of others reach.
	fn packages(&self, task: TaskId, copy: &WorkCopy) -> Vec<HostRule> {
		let Some(project) = self.data.world.task(task).map(|task| task.project) else {
			return Vec::new();
		};
		let Ok(harness) = self.harness(project) else {
			return Vec::new();
		};
		let place = Scene::new(project, copy, &copy.root).place;
		packages(&harness, &place)
	}

	fn raised(&mut self, task: TaskId, rise: u64, raised: Result<Walls, Halt>) {
		let place = self.places.of.get_mut(&task);
		let Some(place) = place.filter(|place| place.rise == rise) else {
			self.places.end(move || drop(raised));
			return;
		};
		match raised {
			Ok(walls) => {
				place.wall = Barrier::Up(walls);
				self.renew_keys(task);
				self.bring_agent(task);
				self.run_terminals(task);
				self.give_wall(task);
			}
			Err(halt) => self.no_wall(task, halt),
		}
	}

	fn no_wall(&mut self, task: TaskId, halt: Halt) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		place.wall = Barrier::Down;
		place.rise = 0;
		let agent_waits = matches!(place.stage, Stage::Starting);
		let waiting = mem::take(&mut place.waiting);
		self.fail_terminals(task, &halt);
		for then in waiting {
			then(self, Err(halt.clone()));
		}
		if agent_waits {
			self.halt(task, halt);
		}
	}

	/// Starts the agent that waits for the wall. Does nothing while it is not up.
	fn bring_agent(&mut self, task: TaskId) {
		let (Some(tools), Some(place)) = (&self.places.tools, self.places.of.get(&task)) else {
			return;
		};
		let (Stage::Starting, Barrier::Up(walls)) = (&place.stage, &place.wall) else {
			return;
		};
		let (Some(copy), Some(known)) = (&place.kept.copy, self.data.world.task(task)) else {
			return;
		};
		let job = Job {
			agent: known.agent,
			copy: copy.clone(),
			folders: Folders::new(tools.data.clone(), task),
			keys: None,
			others: self.is_of_others(task),
			packages: Vec::new(),
			objects: None,
		};
		let (bring, turn, agent) = (tools.bring, place.turn, known.agent);
		let wall = Arc::downgrade(&walls.agent);
		let runner = job.others.then(|| {
			let back = self.back();
			Arc::new(Runner {
				wall: Arc::downgrade(&walls.code),
				folder: copy.folder.clone(),
				guard: place.guard.clone(),
				scene: self.scene(task, known.project, known.agent, copy, &tools.data),
				ran: Box::new(move |ran| {
					back.apply(move |state| state.note_runs(task, vec![ran]));
				}),
			})
		});
		self.work(
			"agent",
			move || {
				let brought = bring(&job)?;
				// It is gone when the task was closed meanwhile.
				let Some(wall) = wall.upgrade() else {
					return Ok(None);
				};
				let command = brought(&wall).map_err(Halt::Wall)?;
				let server = runner.map(|runner| {
					let take = move |call| runner.take(call);
					Server::open(wall.temporary(), vec![apart::tool()], take)
				});
				let server = server.transpose();
				Ok(Some((
					command,
					server.map_err(|error| Halt::Wall(error.into()))?,
				)))
			},
			move |state, command| match command {
				Ok(Some((command, server))) => state.brought(task, turn, agent, command, server),
				Ok(None) => {}
				Err(halt) => {
					if state.at_turn(task, turn).is_some() {
						state.halt(task, halt);
					}
				}
			},
		);
	}

	/// Where the agent of a task is, for who judges what it does.
	fn scene(
		&self,
		task: TaskId,
		project: ProjectId,
		agent: Agent,
		copy: &WorkCopy,
		data: &Path,
	) -> Scene {
		let folders = Folders::new(data.to_owned(), task);
		let plans = Account::of(agent, data).plans();
		Scene::new(project, copy, &folders.private)
			.plans_in(plans)
			.apart_in(self.is_of_others(task).then_some(folders.apart))
	}

	fn brought(
		&mut self,
		task: TaskId,
		turn: u64,
		agent: Agent,
		command: Command,
		server: Option<Server>,
	) {
		let back = self.back();
		let project = self.data.world.task(task).map(|task| task.project);
		let at = self.copy_at(task);
		let instructions = at.as_ref().map(|at| {
			let private = Folders::new(at.data.clone(), task).private;
			self.instructions(task, &private)
		});
		let conversation = self
			.data
			.conversations
			.get(&task)
			.cloned()
			.unwrap_or_default();
		let unsent = (self.places.of.get(&task)).map(|place| place.kept.unsent.clone());
		let (conversation, said, answered) = take_unsent(&conversation, unsent.unwrap_or_default());
		let duty = self.duty_for(task);
		let doer = self.who(task, duty);
		let mut said: Vec<_> = said
			.into_iter()
			.map(|(written, files)| {
				let told = Told {
					source: self.source_of(task, &written),
					voice: self.voice_of(task, &written),
					written,
					..Told::default()
				};
				(told, files)
			})
			.collect();
		if let Some(place) = self.places.of.get_mut(&task) {
			// Another session has nothing of it.
			place
				.kept
				.overheard
				.iter_mut()
				.for_each(|it| it.is_told = false);
		}
		if let Some((last, _)) = said.last_mut() {
			last.aside = self.tell_overheard(task);
		}
		let Some((at, project)) = at.zip(project) else {
			return;
		};
		let mut scene = self.scene(task, project, agent, &at.copy, &at.data);
		let strange = self.is_of_others(task);
		self.give_rules(task);
		let Some(place) = self.at_turn(task, turn) else {
			return;
		};
		if place.kept.rounds.was_cut() {
			place.finish.go_on();
		}
		let Barrier::Up(walls) = &place.wall else {
			return;
		};
		let temporary = walls.agent.temporary().to_owned();
		scene.place.writable.push(temporary);
		scene.before = {
			let (project, copies, copy) =
				(at.project.clone(), at.data.join("copies"), at.copy.clone());
			Box::new(move |path| {
				let repository = Repository::open(&project, &copies).ok()?;
				repository.before(&copy, path).ok()?
			})
		};
		let adds = move || {
			let repository = Repository::open(&at.project, &at.data.join("copies"))?;
			let files = repository.additions(&at.copy)?;
			Ok(files.into_iter().map(|(_, text)| text).collect())
		};
		let told = back.clone();
		let judge = place.guard.judge(scene, adds, move |hit| {
			let now = SystemTime::now();
			told.apply(move |state| {
				state.add_fact(task, now, What::Limit { hit, allowed: None });
			});
		});
		let folder = place
			.kept
			.copy
			.as_ref()
			.map(|copy| copy.folder.clone())
			.unwrap_or_default();
		let attached = |files: Vec<PathBuf>| {
			// One that is gone is not in the conversation that comes back, so it is seen.
			files
				.iter()
				.filter_map(|file| Attachment::read(file, &folder).ok())
				.collect()
		};
		let said = said
			.into_iter()
			.map(|(told, files)| Told {
				attachments: attached(files),
				..told
			})
			.collect();
		let session = Session::open(
			command,
			Start {
				agent,
				folder: folder.clone(),
				boxed: true,
				judge: Some(judge),
				instructions,
				tools: server.as_ref().map(Server::door),
				bare: false,
				strange,
				mode: place.kept.mode,
				duty,
				model: doer.model,
				effort: doer.effort,
				session: place.kept.session.clone(),
				conversation,
				answered,
				said,
				unfinished: place.kept.unfinished,
			},
			move |live| back.apply(move |state| state.heard(task, turn, live)),
		);
		place.noted = Spent::default();
		(place.quota, place.cap) = (None, None);
		place.tools = server;
		place.stage = Stage::On(session);
		place.duty = duty;
	}

	/// What holds in a task, for who judges what its agents do. Gives who does.
	fn give_rules(&mut self, task: TaskId) -> Option<Guard> {
		let project = self.data.world.task(task)?.project;
		let harness = self.harness(project).ok();
		let permissions = self.permissions(project);
		let plan = self.plan(task);
		let guard = &self.places.of.get(&task)?.guard;
		guard.change(|rules| {
			(rules.harness, rules.plan) = (harness, plan);
			(rules.searches, rules.starts_web) = (permissions.searches, permissions.starts_web);
		});
		Some(guard.clone())
	}

	/// The person changed what holds in the projects: for the agents at work, from now on.
	pub(crate) fn change_limits(&self) {
		for (task, place) in &self.places.of {
			let project = self.data.world.task(*task).map(|task| task.project);
			let Some(project) = project else {
				continue;
			};
			let harness = self.harness(project).ok();
			let permissions = self.permissions(project);
			place.guard.change(|rules| {
				rules.harness = harness;
				(rules.searches, rules.starts_web) = (permissions.searches, permissions.starts_web);
			});
			if self.is_of_others(*task)
				&& let (Barrier::Up(walls), Some(copy)) = (&place.wall, &place.kept.copy)
			{
				walls.code.set_hosts(self.packages(*task, copy));
			}
			if let Stage::On(session) = &place.stage {
				session.rules_changed();
			}
		}
	}

	/// The keys of a project are others: for its tasks with a wall, from now on.
	pub(crate) fn give_keys(&mut self, project: ProjectId) {
		let of_it = |task: &&TaskId| {
			self.data
				.world
				.task(**task)
				.is_some_and(|it| it.project == project)
		};
		let tasks: Vec<_> = self.places.of.keys().filter(of_it).copied().collect();
		for task in tasks {
			if let Some(keys) = self
				.places
				.of
				.get(&task)
				.and_then(|place| place.keys.clone())
			{
				keys.set(self.keys_of(task));
				self.renew_keys(task);
			}
		}
	}

	/// Makes the wall of a task take the keys that there are now. What changes while it goes up would be
	/// missed otherwise.
	fn renew_keys(&self, task: TaskId) {
		if self.is_of_others(task) {
			return;
		}
		let Some(Barrier::Up(walls)) = self.places.of.get(&task).map(|place| &place.wall) else {
			return;
		};
		let wall = Arc::downgrade(&walls.agent);
		self.work(
			"renew keys",
			move || wall.upgrade().map_or(Ok(()), |wall| wall.renew_keys()),
			|state, renewed| {
				if let Err(error) = renewed {
					state.tell(Update::Failed(StoreError::from(error).into()));
				}
			},
		);
	}

	fn heard(&mut self, task: TaskId, turn: u64, live: Live) {
		let Some(place) = self.at_turn(task, turn) else {
			return;
		};
		// A short turn can begin and end without being heard.
		if matches!(live.now, Now::Working { .. }) || live.spent.worked > place.noted.worked {
			place.finish.begin();
			if place.handed.planner == Planner::Asked {
				place.handed.planner = Planner::Plans;
			}
		}
		place.kept.session = live.session;
		let (ran, opened, began) = (live.ran, live.opened, live.began);
		place.results.began(began);
		place.handed.rested = live.rested;
		let has_models = !live.models.is_empty() && place.desk.models != live.models;
		place.kept.unfinished = live.unfinished;
		let has_planned = place.kept.mode == Mode::Plan && live.mode != Mode::Plan;
		place.kept.mode = live.mode;
		// The others have theirs only for what they do.
		if live.duty == Duty::Writes {
			place.kept.model.clone_from(&live.model);
		}
		if live.unsent.is_empty() {
			place.kept.overheard.retain(|it| !it.is_told);
		}
		place.kept.unsent = live.unsent;
		self.leave_round(task);
		let old = self.data.conversations.get(&task);
		let is_new = old.is_none_or(|old| !same(old, &live.conversation));
		if is_new {
			let mut conversation = live.conversation;
			if let Some(ready) = old.and_then(|old| old.ready) {
				Arc::make_mut(&mut conversation).ready = Some(ready);
			}
			self.data.conversations.insert(task, conversation);
		}
		if has_models && let Some(known) = self.data.world.task(task) {
			self.keep_models(known.agent, &live.models);
		}
		self.show_desk(task, |desk| {
			desk.now = live.now;
			desk.ask = live.ask;
			desk.mode = live.mode;
			desk.model = live.model;
			desk.models = live.models;
		});
		self.note_runs(task, ran);
		self.note_opened(task, opened);
		// It goes on with what it planned in the same turn.
		if has_planned {
			let duty = self.duty_for(task);
			self.serve(task, duty);
		}
		let goes_on = self.goes_on(task);
		self.leave_voice(task);
		if !goes_on {
			self.end_results(task);
		}
		self.show_cap(task);
		if self.set_ready(task) || is_new {
			self.tell_conversation(task);
		}
		if !goes_on {
			self.follow_agent(task);
			self.open_alone(task);
		}
		self.note_spent(task, live.spent);
		self.keep_to_caps(task, live.quota, live.failing);
	}

	/// Notes what was spent since the last time: the tokens as they come, and the time with them or
	/// once the agent rests.
	fn note_spent(&mut self, task: TaskId, spent: Spent) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let rests = !matches!(place.desk.now, Now::Working { .. } | Now::Stopping);
		if !matches!(place.stage, Stage::On(_)) {
			return;
		}
		let tokens = spent.tokens.saturating_sub(place.noted.tokens);
		let worked = spent.worked.saturating_sub(place.noted.worked);
		if tokens > 0 || (rests && !worked.is_zero()) {
			place.noted = spent;
			place.spent = place.spent.saturating_add(tokens);
			if let Some(agent) = self.data.world.task(task).map(|task| task.agent) {
				self.record_use(task, agent, tokens, worked);
			}
			if rests {
				self.refresh_page();
			}
		}
		if matches!(
			self.places.of.get(&task).map(|place| &place.desk.now),
			Some(Now::Idle { .. } | Now::Gone { .. })
		) {
			self.look_for_unsent(task);
		}
	}

	/// Looks at what the task changes, from now until it is closed.
	fn watch(&mut self, task: TaskId) {
		let Some(copies) = self
			.places
			.tools
			.as_ref()
			.map(|tools| Folders::new(tools.data.clone(), task).copies)
		else {
			return;
		};
		let Some(project) = self
			.data
			.world
			.task(task)
			.and_then(|task| self.data.world.project(task.project))
			.map(|project| project.path.clone())
		else {
			return;
		};
		let back = self.back();
		let ticks = self.ticks(task);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let (Watch::Off, Some(copy)) = (&place.watch, place.kept.copy.clone()) else {
			return;
		};
		place.watch = Watch::Starting;
		self.work(
			"watch",
			move || {
				let tell = move |told| back.apply(move |state| state.changed(task, told));
				Repository::open(&project, &copies)?.watch(&copy, ticks, tell)
			},
			move |state, watching| {
				if let Some(place) = state.places.of.get_mut(&task)
					// It may have been closed meanwhile.
					&& matches!(place.watch, Watch::Starting)
				{
					let (watch, failed) = match watching {
						Ok(watching) => (Watch::On(watching), None),
						Err(error) => (Watch::Off, Some(error)),
					};
					place.watch = watch;
					if let Some(error) = failed.filter(|error| *error != GitError::Gone) {
						state.tell(Update::Failed(Failure::Changes(error)));
					}
					state.tell_review(task);
					state.carry_on(task);
				}
			},
		);
	}

	fn changed(&mut self, task: TaskId, told: Result<Arc<Changes>, GitError>) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		match told {
			_ if matches!(place.watch, Watch::Off) => {}
			Ok(changes) => {
				place.is_blind = false;
				self.note_edits(task, &changes);
				self.set_changes(task, changes);
				let goes_on = self.goes_on(task);
				if self.set_ready(task) {
					self.tell_conversation(task);
				}
				self.look_for_unsent(task);
				self.show_results(task);
				if !goes_on
					&& let Some(Stage::On(_)) = self.places.of.get(&task).map(|place| &place.stage)
				{
					self.follow_agent(task);
					self.open_alone(task);
				}
			}
			// There is nothing to look at. The next start brings the copy back.
			Err(GitError::Gone) => {
				place.watch = Watch::Off;
				self.tell_review(task);
				self.copy_read(task, None, false);
			}
			// It is tried again with the next change, and who keeps git busy makes one when it ends.
			Err(GitError::Busy) => {}
			Err(error) => {
				if !mem::replace(&mut place.is_blind, true) {
					self.tell(Update::Failed(Failure::Changes(error)));
				}
			}
		}
	}

	/// Does what comes after the agent of a task, if it has come to rest. False when it is for the
	/// person.
	fn goes_on(&mut self, task: TaskId) -> bool {
		// What it left is not known yet.
		let is_reading = (self.places.of.get(&task)).is_some_and(|it| it.finish.is_reading());
		is_reading || self.read_hand_ins(task) || self.bring_called(task) || self.finish(task)
	}

	/// What there is to review, once the agent rests. Says whether it is not the same.
	fn set_ready(&mut self, task: TaskId) -> bool {
		let Some(place) = self.places.of.get(&task) else {
			return false;
		};
		let rests = matches!(place.desk.now, Now::Idle { .. } | Now::Gone { .. });
		let is_busy = place.finish.is_busy();
		let unchecked = self.unchecked(task);
		place.guard.change(|rules| {
			if let (Some(changes), Some(copy)) = (self.data.changes.get(&task), &place.kept.copy) {
				rules.see(changes, copy);
			}
			if rests {
				rules.rest();
			}
		});
		let ready = self
			.data
			.changes
			.get(&task)
			.filter(|changes| rests && !is_busy && !changes.files.is_empty())
			.map(|changes| Ready {
				files: changes.files.len(),
				added: changes.files.iter().map(|file| file.added).sum(),
				removed: changes.files.iter().map(|file| file.removed).sum(),
				unchecked,
			});
		match self.data.conversations.get_mut(&task) {
			Some(conversation) if conversation.ready != ready => {
				Arc::make_mut(conversation).ready = ready;
				true
			}
			_ => false,
		}
	}

	/// Puts the task in the state its agent is in.
	fn follow_agent(&mut self, task: TaskId) {
		if self.follow_visit(task) {
			return;
		}
		let pull = self.pull_says(task);
		let Some(place) = self.places.of.get(&task) else {
			return;
		};
		let desk = &place.desk;
		let conversation = self.data.conversations.get(&task);
		let asks = conversation.is_some_and(|it| it.open_question().is_some());
		let has_changes = conversation.is_some_and(|it| it.ready.is_some());
		let state = match &desk.now {
			Now::Working { doing, step } => TaskState::Working {
				doing: step.clone().unwrap_or_else(|| in_words(doing)),
			},
			Now::Asking => TaskState::Waiting(match desk.ask.as_ref().map(|ask| &ask.kind) {
				Some(AskKind::Plan { .. }) => Need::Plan,
				_ => Need::Answer,
			}),
			Now::Idle { .. } | Now::Gone { .. } if desk.halt.is_some() => TaskState::Paused,
			Now::Idle { trouble: Some(_) } | Now::Gone { trouble: Some(_) } => TaskState::Paused,
			Now::Idle { trouble: None } | Now::Gone { trouble: None }
				if desk.unsent == 0 && self.plan_waits(task) =>
			{
				TaskState::Waiting(Need::Plan)
			}
			Now::Idle { trouble: None } | Now::Gone { trouble: None } if desk.unsent == 0 => {
				// With a pull request, what is left to do is there.
				pull.filter(|_| !asks)
					.unwrap_or(TaskState::Waiting(if has_changes {
						Need::Review { question: asks }
					} else {
						Need::Answer
					}))
			}
			// The person stopped it before it had what they said.
			Now::Idle { .. } | Now::Gone { .. } => TaskState::Paused,
			Now::Starting | Now::Stopping => return,
		};
		self.set_state(task, state);
	}

	fn halt(&mut self, task: TaskId, halt: Halt) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		place.stage = Stage::Off;
		place.turn = 0;
		self.show_desk(task, |desk| {
			desk.now = Now::Gone { trouble: None };
			desk.halt = Some(halt);
			desk.waits = false;
		});
		self.set_state(task, TaskState::Paused);
	}

	fn at_turn(&mut self, task: TaskId, turn: u64) -> Option<&mut Place> {
		self.places
			.of
			.get_mut(&task)
			.filter(|place| place.turn == turn)
	}

	fn show_desk(&mut self, task: TaskId, change: impl FnOnce(&mut Desk)) {
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		let mut desk = Desk::clone(&place.desk);
		change(&mut desk);
		desk.unsent = place.kept.unsent.len();
		if *place.desk != desk {
			place.desk = Arc::new(desk);
			let desk = place.desk.clone();
			self.tell(Update::Desk(task, desk));
		}
	}

	pub(crate) fn set_state(&mut self, task: TaskId, state: TaskState) {
		let Some(known) = self.data.world.task(task) else {
			return;
		};
		if known.state == state {
			return;
		}
		// What it is doing changes all the time, and it has been working since it began.
		let is_same_kind = mem::discriminant(&known.state) == mem::discriminant(&state);
		let stops = !is_same_kind && matches!(known.state, TaskState::Working { .. });
		self.change_task(task, |task| {
			if !is_same_kind {
				task.changed_at = SystemTime::now();
			}
			task.state = state;
		});
		if !is_same_kind {
			self.start_waiting();
		}
		if stops {
			self.note_commits(task);
		}
	}

	/// Nothing runs when Astreo opens, whatever it was doing when it closed.
	pub(crate) fn rest_tasks(&mut self) {
		for project in &mut self.data.world.projects {
			let is_working = |task: &Arc<Task>| matches!(task.state, TaskState::Working { .. });
			if !project.tasks.iter().any(is_working) {
				continue;
			}
			for task in &mut Arc::make_mut(project).tasks {
				if is_working(task) {
					Arc::make_mut(task).state = TaskState::Paused;
				}
			}
		}
	}
}

/// The same but for what is there to review, which the session does not know.
fn same(one: &Conversation, other: &Conversation) -> bool {
	one.model == other.model
		&& one.context == other.context
		&& one.entries.len() == other.entries.len()
		&& one
			.entries
			.iter()
			.zip(&other.entries)
			.all(|(one, other)| Arc::ptr_eq(one, other) || one == other)
}

/// What the person said, and the files they attached.
type Message = (Written, Vec<PathBuf>);
type Answer = (QuestionId, String);

/// Takes from a conversation the messages that are going to be said again, with what was attached to
/// them. Gives the answers apart: what they answer stays where it is.
fn take_unsent(
	conversation: &Arc<Conversation>,
	unsent: Vec<Unsent>,
) -> (Arc<Conversation>, Vec<Message>, Vec<Answer>) {
	let mut rest = conversation.clone();
	let (mut messages, mut answers) = (Vec::new(), Vec::new());
	for it in unsent.into_iter().rev() {
		let said = match it {
			Unsent::Answer(question, said) => {
				answers.push((question, said));
				continue;
			}
			Unsent::Said(said) => said,
		};
		let mut files = Vec::new();
		let is_it =
			|entry: &Arc<Entry>| matches!(&**entry, Entry::Person { text } if *text == said);
		if let Some(at) = rest.entries.iter().rposition(is_it) {
			let entries = &mut Arc::make_mut(&mut rest).entries;
			if let Some(Entry::Files { paths }) = entries.get(at + 1).map(|entry| &**entry) {
				files.clone_from(paths);
				entries.remove(at + 1);
			}
			entries.remove(at);
		}
		messages.push((said, files));
	}
	messages.reverse();
	answers.reverse();
	(rest, messages, answers)
}

/// What can be said of it without words of any language. Nothing when there is none.
fn in_words(doing: &Doing) -> String {
	match doing {
		Doing::Thinking { about: what }
		| Doing::Editing { path: what }
		| Doing::Running { line: what }
		| Doing::Looking { at: what }
		| Doing::Browsing { what }
		| Doing::Using { what } => what.clone(),
		Doing::Writing | Doing::Compacting => String::new(),
	}
}
