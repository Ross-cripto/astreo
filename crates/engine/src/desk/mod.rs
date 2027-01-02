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
mod hear;
mod hosts;
mod nest;
mod project_terminals;
mod remember;
mod results;
mod round;
mod script;
mod shell;
mod start;
mod terminals;
#[cfg(test)]
pub(crate) mod tests;
mod trial;
mod visit;
mod wall;

use std::{
	collections::HashMap,
	convert::Infallible,
	fs, io, mem,
	path::{Path, PathBuf},
	sync::{Arc, mpsc},
	thread::{self, JoinHandle},
	time::SystemTime,
};

use apart::Walls;
pub(crate) use apart::packages;

pub(crate) use bring::{APART, Brought, own_hosts, private_folder};
use bring::{Folders, Job, bring, raise};
use call::{Call, Overheard};
use facts::HandedIn;
use finish::Finish;
use guard::Guard;
use round::Rounds;
use serde::{Deserialize, Serialize};
use terminals::Held;
pub use visit::Visiting;
use visit::{Visit, Visits};

use crate::{
	Agent, Cap, Conversation, Duty, Entry, GitError, ProjectId, QuestionId, StoreError, Task,
	TaskId, TaskState, Update, Watching, WorkCopy, Written,
	agent::{
		AdapterError, Ask, FindError, Mode, Model, Now, Quota, Session, Spent, Told, Trouble,
		Unsent,
	},
	engine::State,
	keys::TaskKeys,
	sandbox::{Enclosure, WallError},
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
	/// What the person let it get into, by name.
	hosts: Vec<String>,
	refused_hosts: Vec<String>,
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
	/// The ones its agent has.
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
		self.leave_asked_hosts(task);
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
