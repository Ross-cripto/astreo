//! What the engine does with the bots.

use std::{
	collections::{HashMap, VecDeque},
	path::PathBuf,
	sync::Arc,
	time::SystemTime,
};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::{
	Ability, Asked, Brings, Browser, Chart, Choices, Control, Did, Face, Friend, Go, Heard, Held,
	Hold, Inside, Job, Keeps, Leave, Line, Measure, Memory, Mind, NewBot, NewJob, Owner, Piece,
	Point, Power, Ran, Request, Run, Said, Snag, Source, Steps, Talk, Tells, Turn, Verdict, View,
	Voice, What, Why,
	about::About,
	bring::{grants, says_yes},
	clock::Clock,
	in_harness::InHarness,
	is_never, keep,
	mornings::Morning,
	projects_of, view,
};
use crate::{
	Agent, Bot, BotId, BotState, JobId, LineId, ProjectId, QuestionId, Role, SpecialistId, Start,
	TaskId, Update, Written,
	browser::{Hands, Page},
	clients::Viewer,
	engine::State,
	others::Upload,
};

/// What the window asks about the bots.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BotCommand {
	/// The person looks at a bot: send what was said, now and each time it changes.
	Open(BotId),
	/// The person looks at something else.
	Leave,
	/// There is a bot from the start, to ask it for anything. With one already, this does nothing.
	Helper {
		name: String,
		purpose: String,
		hello: String,
	},
	/// A new bot, which says `hello` and waits for what it is for.
	Make {
		name: String,
		hello: String,
		/// Without one it gets a face that few have.
		face: Option<Face>,
	},
	/// What is not given stays as it was.
	Change {
		bot: BotId,
		name: Option<String>,
		purpose: Option<String>,
		face: Option<Face>,
	},
	/// Takes away a bot with all it has said and remembers. The one that was there from the start
	/// stays.
	Remove(BotId),
	Say {
		bot: BotId,
		text: Written,
	},
	/// What it thinks with from now on. Without one, what all of them do.
	Think {
		bot: BotId,
		role: Option<Role>,
	},
	/// Chooses an answer. `job` is the task it offered as the person left it.
	Answer {
		bot: BotId,
		question: QuestionId,
		answer: String,
		job: Option<NewJob>,
	},
	/// The only way for a bot to get an ability it asked for.
	Give {
		bot: BotId,
		request: QuestionId,
		given: bool,
		per_day: Option<u32>,
		/// How the person said it.
		answer: String,
	},
	/// Takes back what it may do. By hand, it also lets it ask about what was not its thing.
	Hold {
		bot: BotId,
		what: Held,
		hold: Hold,
	},
	/// It does none of its tasks until the person wakes it, writes to it or has it do something.
	Pause {
		bot: BotId,
		paused: bool,
	},
	Stop(BotId),
	/// Tries again what it could not finish.
	Retry(BotId),
	/// Tries again to bring the project that it could not, as the person wanted it. `answer` is how
	/// they say so.
	BringAgain {
		bot: BotId,
		answer: String,
	},
	/// Chooses an answer of the question about uploading a project, with who will see it as the person
	/// left it there. Any other way to say yes is to one that nobody else sees.
	Upload {
		bot: BotId,
		question: QuestionId,
		answer: String,
		public: bool,
	},
	/// The same with a project that could not be uploaded, as the person wanted it.
	UploadAgain {
		bot: BotId,
		answer: String,
	},
	/// The person wants one more project, which the bot Astreo comes with adds by talking. `hello` is
	/// how it asks which.
	NewProject {
		bot: BotId,
		hello: String,
	},
	/// The person wants an agent for one job, which that bot makes too, or to change one that it made.
	/// `hello` is how it asks for what.
	NewAgent {
		bot: BotId,
		changes: Option<SpecialistId>,
		hello: String,
	},
	AddJob {
		bot: BotId,
		job: NewJob,
	},
	ChangeJob {
		bot: BotId,
		job: JobId,
		change: JobChange,
	},
	RemoveJob {
		bot: BotId,
		job: JobId,
	},
	/// Does a task now. Its next time is still the same.
	RunJob {
		bot: BotId,
		job: JobId,
	},
	/// Leaves out the next time of a task.
	SkipJob {
		bot: BotId,
		job: JobId,
	},
	/// Gives Ayudante, once, the jobs that tell what waits.
	Mornings(Vec<Morning>),
	Control {
		bot: BotId,
		control: Control,
	},
	/// Moves its browser. Only the person does it this way, while they have the control.
	Go {
		bot: BotId,
		to: Go,
	},
	/// When something learnt is kept.
	Keep(Keeps),
	/// Writes a line of memory, or changes `line`.
	Write {
		owner: Owner,
		line: Option<LineId>,
		text: String,
	},
	Forget(LineId),
	/// Says yes or no to something a bot or an agent wants to remember.
	AnswerProposal {
		proposal: LineId,
		yes: bool,
		text: String,
	},
	/// Takes back a [`MemoryChange`](super::MemoryChange).
	Undo(LineId),
	/// The person has seen what was kept there without asking them.
	SeeMemory(Owner),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum JobChange {
	On(bool),
	What(String),
	When(super::Schedule),
	View(View),
	Tells(Tells),
}

/// What the engine knows of the bots besides what is kept.
#[derive(Default)]
pub(crate) struct Bots {
	mind: Option<Arc<dyn Mind>>,
	/// The bots that are thinking now.
	pub(super) turns: HashMap<BotId, Now>,
	/// What each has to do after that, or when another one ends.
	pub(super) later: HashMap<BotId, VecDeque<Later>>,
	/// What could not be done, for when the person tries again, and why.
	pub(super) failed: HashMap<BotId, (Vec<Later>, Snag)>,
	/// What goes on in each conversation where a harness is made.
	pub(super) in_harness: HashMap<ProjectId, InHarness>,
	pub(super) count: u64,
	/// In each window.
	open: HashMap<Viewer, BotId>,
	clock: Option<Clock>,
	pub(super) saved: keep::Saved,
	/// Who asks now speaks where a harness is made, which has nothing to do with the turn of the bot.
	pub(super) aside: bool,
}

#[derive(Clone)]
pub(super) struct Later {
	/// When it was asked for, among all of them.
	pub(super) number: u64,
	pub(super) why: Why,
	pub(super) text: Written,
	pub(super) with: With,
}

/// What comes with the words of a turn.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct With {
	/// The person chose them among the answers that a bot wrote.
	pub(super) chosen: bool,
	/// What the person has just said yes to, for this turn alone. Another day it asks again.
	#[serde(skip)]
	pub(super) once: Option<Power>,
	/// The task of its own that it does, also when it goes on with what another bot answered.
	pub(super) job: Option<JobId>,
	/// What that task has measured, and whether it went bad.
	pub(super) measured: Option<Measure>,
	pub(super) bad: bool,
	/// How many times it has asked other bots for this.
	pub(super) asked: u8,
	/// It had opened or made something before it failed, and doing it again does that again.
	pub(super) acted: bool,
	/// How the bot that asks goes on once it has its answer.
	pub(super) goes_on: Option<Box<With>>,
}

pub(super) struct Now {
	pub(super) number: u64,
	pub(super) why: Why,
	pub(super) text: Written,
	pub(super) with: With,
	/// Who it thinks with, once it is known.
	pub(super) agent: Option<Agent>,
	/// How the bot was before, for a turn the person does not hear about.
	before: (BotState, String),
	pub(super) pieces: Vec<Arc<Piece>>,
	/// Where in the conversation it is being written.
	place: Option<usize>,
	brings: Option<Brings>,
	about: About,
	/// It waits for the person.
	pub(super) asks: bool,
}

impl With {
	fn chosen(chosen: bool) -> Self {
		Self {
			chosen,
			..Self::default()
		}
	}
}

impl Now {
	/// The person hears it as it is said. What comes of a task is shown whole at its end.
	fn is_talk(&self) -> bool {
		self.why.is_talk() && self.with.job.is_none()
	}

	/// Whether doing it again could do something twice.
	fn has_acted(&self) -> bool {
		let acts = |piece: &Arc<Piece>| {
			matches!(
				**piece,
				Piece::Task(_) | Piece::NewJob(_) | Piece::Project { .. }
			)
		};
		self.with.acted || self.pieces.iter().any(acts)
	}
}

impl Bots {
	/// Two bots could ask each other for ever.
	const MOST_ASKED: u8 = 3;

	pub(crate) fn mind(&self) -> Option<Arc<dyn Mind>> {
		self.mind.clone()
	}

	/// One is thinking, or a harness is being made.
	pub(crate) fn at_work(&self) -> bool {
		!self.turns.is_empty() || self.in_harness.values().any(InHarness::is_busy)
	}

	pub(crate) fn projects(&self) -> Option<PathBuf> {
		self.mind.as_ref()?.projects()
	}

	/// For when the engine ends. Nobody is told anything more.
	pub(crate) fn take_mind(&mut self) -> Option<Arc<dyn Mind>> {
		self.mind.take()
	}

	pub(super) fn is_harness_turn(&self, project: ProjectId, turn: u64) -> bool {
		(self.in_harness.get(&project)).is_some_and(|harness| harness.turn() == Some(turn))
	}

	pub(super) fn is_turn(&self, bot: BotId, number: u64) -> bool {
		self.turns
			.get(&bot)
			.is_some_and(|turn| turn.number == number)
	}

	fn turn_of(&self, bot: BotId) -> Option<&Now> {
		self.turns.get(&bot).filter(|_| !self.aside)
	}

	/// The bot that asked for what this one is doing now.
	pub(super) fn asker(&self, bot: BotId) -> Option<BotId> {
		match self.turn_of(bot)?.why {
			Why::Bot(asker) => Some(asker),
			_ => None,
		}
	}

	/// What the person said yes to just before this turn, for one time and nothing else.
	pub(crate) fn once(&self, bot: BotId) -> Option<&Power> {
		self.turn_of(bot)?.with.once.as_ref()
	}

	/// What the person took back is not done with a yes that they gave before.
	pub(super) fn forget_once(&mut self, bot: BotId, power: &Power) {
		let now = self.turns.get_mut(&bot).map(|turn| &mut turn.with);
		let later = self.later.get_mut(&bot).into_iter().flatten();
		let failed = (self.failed.get_mut(&bot).into_iter()).flat_map(|(failed, _)| failed);
		let all = now
			.into_iter()
			.chain(later.chain(failed).map(|later| &mut later.with));
		for with in all {
			with.once.take_if(|once| power.covers(once));
		}
	}

	/// Whether it may ask another bot now. One that was asked answers with what it has.
	pub(crate) fn asks_others(&self, bot: BotId) -> bool {
		self.turn_of(bot).is_some_and(|turn| {
			!matches!(turn.why, Why::Bot(_)) && turn.with.asked < Self::MOST_ASKED
		})
	}

	pub(super) fn later_of(&mut self, why: Why, text: Written, with: With) -> Later {
		self.count += 1;
		Later {
			number: self.count,
			why,
			text,
			with,
		}
	}

	pub(super) fn keep_failed(&mut self, bot: BotId, later: Later, why: Snag) {
		let (all, last) = (self.failed.entry(bot)).or_insert_with(|| (Vec::new(), why.clone()));
		all.push(later);
		*last = why;
	}

	/// The person goes on with something else, or a task is done again by itself.
	fn forget_failed(&mut self, bot: BotId, next: &Later) {
		let Some((failed, _)) = self.failed.get_mut(&bot) else {
			return;
		};
		failed.retain(|it| next.with.job.is_some() && it.with.job != next.with.job);
		if failed.is_empty() {
			self.failed.remove(&bot);
		}
	}

	/// Whether a bot does one of its tasks, or is going to, or waits for another bot to go on with it.
	fn is_at_job(&self, bot: BotId, id: JobId) -> bool {
		let now = (self.turns.iter()).map(|(at, turn)| (at, &turn.why, &turn.with));
		let later = (self.later.iter())
			.flat_map(|(at, later)| later.iter().map(move |it| (at, &it.why, &it.with)));
		now.chain(later)
			.any(|(at, why, with)| match (why, &with.goes_on) {
				(Why::Bot(asker), Some(with)) => *asker == bot && with.job == Some(id),
				_ => *at == bot && with.job == Some(id),
			})
	}

	/// What is still being written, which is not worth saving at each word.
	pub(super) fn unfinished(&self, bot: BotId) -> Option<usize> {
		self.turns.get(&bot).and_then(|turn| turn.place)
	}
}

impl State {
	/// Brings back what is kept of the bots and sets their clock.
	pub(crate) fn start_bots(&mut self) {
		let left = self.load_bots();
		self.load_harness_talks();
		// What they were doing was lost with the last Astreo.
		for bot in &mut self.data.world.bots {
			if bot.state == BotState::Working {
				Arc::make_mut(bot).state = BotState::Calm;
			}
		}
		self.keep_paused();
		self.take_up(left, SystemTime::now());
		self.bots.clock = Some(Clock::start(self.back()));
		self.tell_bots();
		self.run_due(SystemTime::now());
	}

	pub(crate) fn tell_bots(&self) {
		for (bot, inside) in &self.data.bots.insides {
			self.tell(Update::Bot(*bot, inside.clone()));
		}
		if *self.data.bots.memory != Memory::default() {
			self.tell_memory();
		}
	}

	pub(crate) fn set_mind(&mut self, mind: Arc<dyn Mind>) {
		self.bots.mind = Some(mind);
		self.see_who_makes_agents();
		self.start_queued();
		self.run_due(SystemTime::now());
	}

	pub(crate) fn handle_bots(&mut self, command: BotCommand) {
		let now = SystemTime::now();
		match command {
			BotCommand::Open(bot) => {
				if self.data.world.bot(bot).is_none() {
					return;
				}
				let viewer = self.clients.asker();
				if self.bots.open.get(&viewer) != Some(&bot) {
					self.leave_bot(viewer);
				}
				self.bots.open.insert(viewer, bot);
				self.load_talk(bot);
				self.tell_talk(bot);
				self.read_bot(bot);
				if let Some(mind) = self.bots.mind() {
					mind.open(Voice {
						bot,
						harness: None,
						turn: 0,
						back: self.back(),
					});
				}
			}
			BotCommand::Leave => self.leave_bot(self.clients.asker()),
			BotCommand::Helper {
				name,
				purpose,
				hello,
			} => {
				let known = self.data.bots.insides.values().any(|inside| inside.helper);
				if !known && self.bots.saved.is_all_read() {
					let face = Face {
						shape: crate::BotShape::Ball,
						color: 0x8b78ff,
					};
					let bot = self.new_bot(name, purpose, hello, face, now);
					self.change_bot(bot, |bot| bot.pinned = true);
					self.change_inside(bot, |inside| {
						inside.helper = true;
						inside.making = false;
					});
				}
			}
			BotCommand::Mornings(mornings) => self.give_mornings(mornings, now),
			BotCommand::Make { name, hello, face } => {
				let face = face.unwrap_or_else(|| self.next_face());
				self.new_bot(name, String::new(), hello, face, now);
			}
			BotCommand::Change {
				bot,
				name,
				purpose,
				face,
			} => self.change_bot_itself(bot, name, purpose, face),
			BotCommand::Remove(bot) => self.remove_bot(bot),
			BotCommand::Say { bot, text } => self.say_to_bot(bot, text, now),
			BotCommand::Answer {
				bot,
				question,
				answer,
				job,
			} => self.answer_bot(bot, question, answer, job, now),
			BotCommand::Give {
				bot,
				request,
				given,
				per_day,
				answer,
			} => self.give(bot, request, given.then_some(per_day), answer, now),
			BotCommand::Hold { bot, what, hold } => self.hold_ability(bot, &what, hold, now),
			BotCommand::Pause { bot, paused } => match paused {
				true => self.pause_bot(bot),
				false => self.wake_bot(bot, now),
			},
			BotCommand::Stop(bot) => {
				if let Some(mind) = self.bots.mind.clone() {
					mind.stop(bot);
				}
				self.stop_bringing(bot);
				self.leave_later(bot, |_| false);
				self.change_queued(bot);
				self.change_browser(bot, |browser| browser.awaited = false);
				self.end_turn(bot, now);
			}
			BotCommand::Think { bot, role } => {
				self.change_inside(bot, |inside| {
					inside.role = role;
					// It says which one it is when it starts.
					(inside.agent, inside.model) = (None, None);
				});
			}
			BotCommand::Retry(bot) => {
				self.wake_bot(bot, now);
				self.retry_bot(bot);
			}
			BotCommand::BringAgain { bot, answer } => {
				if let Some((project, fork)) = self.failed_to_bring(bot) {
					self.close_questions(bot);
					self.note_person(bot, answer.as_str().into(), true, now);
					self.bring_as_said(bot, project, fork, now);
					self.give_turn_with(bot, Why::Person, answer.into(), With::chosen(true));
				}
			}
			BotCommand::Upload {
				bot,
				question,
				answer,
				public,
			} => {
				if public {
					self.will_be_public(bot, question);
				}
				self.answer_bot(bot, question, answer, None, now);
			}
			BotCommand::UploadAgain { bot, answer } => {
				if let Some(upload) = self.failed_to_upload(bot) {
					self.close_questions(bot);
					self.note_person(bot, answer.as_str().into(), true, now);
					self.upload_as_said(bot, upload, now);
					self.give_turn_with(bot, Why::Person, answer.into(), With::chosen(true));
				}
			}
			BotCommand::NewProject { bot, hello } => {
				self.ask_first(bot, Piece::NewProject, hello, now);
			}
			BotCommand::NewAgent {
				bot,
				changes,
				hello,
			} => self.ask_first(bot, Piece::NewAgent { changes }, hello, now),
			BotCommand::AddJob { bot, job } => {
				self.add_job(bot, job, now);
			}
			BotCommand::ChangeJob { bot, job, change } => self.change_job(bot, job, |job| {
				match change {
					JobChange::On(on) => job.on = on,
					JobChange::What(what) => job.what = what,
					JobChange::When(when) => job.when = when,
					JobChange::View(view) => job.view = view,
					JobChange::Tells(tells) => job.tells = tells,
				}
				job.next = job.on.then(|| next(job, now)).flatten();
			}),
			BotCommand::RemoveJob { bot, job } => {
				self.change_inside(bot, |inside| inside.jobs.retain(|known| known.id != job));
				self.set_clock();
			}
			BotCommand::RunJob { bot, job } => {
				self.wake_bot(bot, now);
				self.run_job(bot, job);
			}
			BotCommand::SkipJob { bot, job } => self.change_job(bot, job, |job| {
				job.next = job.next.and_then(|at| next(job, at.max(now)));
			}),
			BotCommand::Control { bot, control } => self.give_browser(bot, control),
			BotCommand::Go { bot, to } => {
				let inside = self.inside(bot);
				if let Some(browser) = &inside.browser
					&& browser.control == Control::Person
				{
					match to {
						Go::Back => browser.page.back(),
						Go::Forward => browser.page.forward(),
						Go::Reload => browser.page.reload(),
					}
				}
			}
			BotCommand::Keep(keeps) => self.change_memory(|memory| memory.set_keeps(keeps)),
			BotCommand::Write { owner, line, text } => self.change_memory(|memory| {
				memory.write(owner, line, &text, Source::Person, now).ok();
			}),
			BotCommand::Forget(line) => self.change_memory(|memory| memory.forget(line, now)),
			BotCommand::AnswerProposal {
				proposal,
				yes,
				text,
			} => self.change_memory(|memory| {
				memory.answer(proposal, yes, &text, now).ok();
			}),
			BotCommand::Undo(change) => self.change_memory(|memory| memory.undo(change)),
			BotCommand::SeeMemory(owner) => {
				if self.data.bots.memory.news(owner).next().is_some() {
					self.change_memory(|memory| memory.see(owner));
				}
			}
		}
	}

	pub(crate) fn inside(&self, bot: BotId) -> Arc<Inside> {
		self.data
			.bots
			.insides
			.get(&bot)
			.cloned()
			.unwrap_or_default()
	}

	pub(crate) fn change_inside(&mut self, bot: BotId, change: impl FnOnce(&mut Inside)) {
		if self.data.world.bot(bot).is_none() {
			return;
		}
		let inside = self.data.bots.insides.entry(bot).or_default();
		change(Arc::make_mut(inside));
		let inside = inside.clone();
		self.tell(Update::Bot(bot, inside));
	}

	fn change_browser(&mut self, bot: BotId, change: impl FnOnce(&mut Browser)) {
		if self.inside(bot).browser.is_some() {
			self.change_inside(bot, |inside| {
				if let Some(browser) = &mut inside.browser {
					change(browser);
				}
			});
		}
	}

	/// Gives the browser of a bot to the person, or back to the bot.
	fn give_browser(&mut self, bot: BotId, control: Control) {
		let inside = self.inside(bot);
		let Some(browser) = &inside.browser else {
			return;
		};
		if browser.control == control {
			return;
		}
		// Where they leave it is somewhere the bot can go on.
		let left_in = (control == Control::Bot).then(|| browser.page.sight().address);
		browser.page.give(match control {
			Control::Bot => Hands::Bot,
			Control::Person => Hands::Person,
		});
		self.change_browser(bot, |browser| {
			browser.control = control;
			browser.left_in = left_in;
		});
		self.go_on_with_browser(bot);
	}

	fn go_on_with_browser(&mut self, bot: BotId) {
		let inside = self.inside(bot);
		let ready = (inside.browser.as_ref())
			.is_some_and(|browser| browser.awaited && browser.control == Control::Bot);
		if ready {
			self.change_browser(bot, |browser| browser.awaited = false);
			self.give_turn(bot, Why::Browser, "".into());
		}
	}

	pub(super) fn forget_browser(&mut self, bot: BotId, page: &Arc<Page>) {
		let inside = self.inside(bot);
		if (inside.browser.as_ref()).is_some_and(|browser| Arc::ptr_eq(&browser.page, page)) {
			self.change_inside(bot, |inside| inside.browser = None);
		}
	}

	pub(super) fn change_bot(&mut self, id: BotId, change: impl FnOnce(&mut Bot)) {
		let bots = &mut self.data.world.bots;
		if let Some(bot) = bots.iter_mut().find(|bot| bot.id == id) {
			change(Arc::make_mut(bot));
			self.tell_world();
		}
	}

	pub(super) fn change_talk(&mut self, bot: BotId, change: impl FnOnce(&mut Vec<Arc<Said>>)) {
		if !self.load_talk(bot) {
			return;
		}
		let talk = self.data.bots.talks.entry(bot).or_default();
		change(&mut Arc::make_mut(talk).said);
		self.tell_talk(bot);
	}

	pub(super) fn tell_talk(&self, bot: BotId) {
		if let Some(talk) = self.data.bots.talks.get(&bot) {
			self.tell(Update::Talk(bot, talk.clone()));
		}
	}

	pub(super) fn tell_memory(&self) {
		self.tell(Update::Memory(self.data.bots.memory.clone()));
	}

	pub(crate) fn change_memory(&mut self, change: impl FnOnce(&mut Memory)) {
		change(Arc::make_mut(&mut self.data.bots.memory));
		self.tell_memory();
	}

	pub(super) fn is_open(&self, bot: BotId) -> bool {
		self.bots.open.values().any(|open| *open == bot)
	}

	fn read_bot(&mut self, bot: BotId) {
		if self.inside(bot).brings.is_some() {
			let waits = self
				.inside(bot)
				.brings
				.as_ref()
				.is_some_and(|brings| brings.question.is_some());
			if !waits {
				self.change_inside(bot, |inside| inside.brings = None);
			}
		}
		if self
			.data
			.world
			.bot(bot)
			.is_some_and(|bot| bot.state == BotState::News)
		{
			self.change_bot(bot, |bot| bot.state = BotState::Calm);
		}
	}

	fn new_bot(
		&mut self,
		name: String,
		purpose: String,
		hello: String,
		face: Face,
		now: SystemTime,
	) -> BotId {
		let used = self.data.world.bots.iter().map(|bot| bot.id.0).max();
		let id = BotId(self.data.bots.last.max(used.unwrap_or(0)) + 1);
		self.data.bots.last = id.0;
		self.data.world.bots.push(Arc::new(Bot {
			id,
			name,
			purpose: purpose.clone(),
			shape: face.shape,
			color: face.color,
			state: BotState::Calm,
			last: hello.clone(),
			changed_at: now,
			pinned: false,
		}));
		let hello = Said {
			at: now,
			what: What::Bot {
				pieces: vec![Arc::new(Piece::Text(hello))],
			},
		};
		self.data.bots.talks.insert(
			id,
			Arc::new(Talk {
				said: vec![Arc::new(hello)],
			}),
		);
		self.change_inside(id, |inside| {
			inside.made_at = now;
			inside.purpose = purpose;
			inside.making = true;
		});
		self.tell_world();
		id
	}

	fn next_face(&self) -> Face {
		let bots = &self.data.world.bots;
		let (shape, color) = Face::FIRST
			.into_iter()
			.min_by_key(|(shape, _)| bots.iter().filter(|bot| bot.shape == *shape).count())
			.expect("there are faces");
		Face { shape, color }
	}

	fn change_bot_itself(
		&mut self,
		bot: BotId,
		name: Option<String>,
		purpose: Option<String>,
		face: Option<Face>,
	) {
		let name = name.map(|name| name.trim().to_owned());
		let purpose = purpose.map(|purpose| purpose.trim().to_owned());
		if let Some(purpose) = &purpose {
			self.change_inside(bot, |inside| inside.purpose.clone_from(purpose));
		}
		self.change_bot(bot, |bot| {
			if let Some(name) = name.filter(|name| !name.is_empty()) {
				bot.name = name;
			}
			if let Some(purpose) = purpose {
				bot.purpose = in_short(&purpose);
			}
			if let Some(face) = face {
				bot.shape = face.shape;
				bot.color = face.color;
			}
		});
	}

	fn remove_bot(&mut self, bot: BotId) {
		if self.inside(bot).helper {
			return;
		}
		if let Some(mind) = &self.bots.mind {
			mind.stop(bot);
		}
		if let Some(turn) = self.bots.turns.remove(&bot) {
			self.go_on_without(bot, turn.why, turn.with);
		}
		self.leave_later(bot, |_| false);
		self.bots.later.remove(&bot);
		self.bots.failed.remove(&bot);
		self.data.world.bots.retain(|known| known.id != bot);
		self.data.bots.insides.remove(&bot);
		self.data.bots.talks.remove(&bot);
		self.change_memory(|memory| {
			memory.drop_owner(Owner::Bot(bot));
		});
		self.set_clock();
		self.tell_world();
		if let Some(mind) = self.bots.mind() {
			mind.forget(bot);
		}
		self.start_queued();
	}

	/// Who looks at a window no longer looks at a bot in it.
	pub(crate) fn leave_bot(&mut self, viewer: Viewer) {
		let Some(bot) = self.bots.open.remove(&viewer) else {
			return;
		};
		if let Some(mind) = &self.bots.mind
			&& !self.bots.open.values().any(|open| *open == bot)
		{
			mind.leave(bot);
		}
	}

	/// What was learnt about a project goes with it.
	pub(crate) fn forget_project(&mut self, project: ProjectId) {
		let owner = Owner::Project(project);
		if Arc::make_mut(&mut self.data.bots.memory).drop_owner(owner) {
			self.tell_memory();
		}
	}

	fn say_to_bot(&mut self, bot: BotId, text: Written, now: SystemTime) {
		let text = text.trimmed();
		if text.is_empty() || self.data.world.bot(bot).is_none() {
			return;
		}
		let said = What::Person {
			text: text.clone(),
			chosen: false,
		};
		let words = said.words();
		if let Some(question) = self.answered_in_words(bot, &words, now) {
			return self.answer_bot(bot, question, words, None, now);
		}
		self.close_questions(bot);
		let inside = self.inside(bot);
		if inside.making && inside.purpose.is_empty() {
			// Until it has thought of better words, it is for what the person says first.
			self.change_bot_itself(bot, None, Some(words), None);
		}
		self.note_person(bot, text.clone(), false, now);
		self.give_turn(bot, Why::Person, text);
	}

	fn note_person(&mut self, bot: BotId, text: Written, chosen: bool, now: SystemTime) {
		self.wake_bot(bot, now);
		self.change_talk(bot, |said| {
			said.push(Arc::new(Said {
				at: now,
				what: What::Person { text, chosen },
			}));
		});
		self.change_inside(bot, |inside| inside.brings = None);
		self.change_bot(bot, |bot| {
			bot.changed_at = now;
			if matches!(bot.state, BotState::News | BotState::Waiting) {
				bot.state = BotState::Calm;
			}
		});
	}

	/// The person went on with something else, so nobody waits for those answers any more.
	fn close_questions(&mut self, bot: BotId) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot).cloned().unwrap_or_default();
		if !talk.said.iter().any(|said| said.waits().is_some()) {
			return;
		}
		self.change_talk(bot, |said| {
			for said in said.iter_mut().filter(|said| said.waits().is_some()) {
				change_pieces(said, |piece| match piece {
					Piece::Question(question) if question.answer.is_none() => {
						question.answer = Some(String::new());
					}
					Piece::Wants(request) if request.given.is_none() => request.given = Some(false),
					_ => {}
				});
			}
		});
	}

	fn answer_bot(
		&mut self,
		bot: BotId,
		id: QuestionId,
		answer: String,
		job: Option<NewJob>,
		now: SystemTime,
	) {
		let mut asked: Option<Choices> = None;
		self.change_talk(bot, |said| {
			for said in said.iter_mut().filter(|said| said.waits() == Some(id)) {
				change_pieces(said, |piece| {
					if let Piece::Question(question) = piece {
						asked = Some(question.clone());
						question.answer = Some(answer.clone());
					}
				});
			}
		});
		let Some(asked) = asked else {
			return;
		};
		// What the bot wrote is not what the person says, even when they choose it.
		let chosen = asked.options.contains(&answer);
		self.note_person(bot, answer.as_str().into(), chosen, now);
		let mut once = None;
		if says_yes(&asked, &answer) {
			once = match asked.power {
				Some(Power::BringProject { project, fork }) => {
					self.bring_as_said(bot, project, fork, now);
					None
				}
				Some(Power::UploadProject {
					project,
					to,
					public,
				}) => {
					self.upload_as_said(bot, Upload::new(project, to, public), now);
					None
				}
				power => power,
			};
			// What it asked before, to find out what it is for, ends nothing.
			self.change_inside(bot, |inside| inside.making &= !inside.introduced);
			if let Some(job) = asked.job.map(|offered| job.unwrap_or(offered)) {
				self.add_job(bot, job, now);
			}
			if let Some(new) = asked.bot {
				self.make_bot(new, now);
			}
			if let Some(new) = asked.agent {
				self.keep_agent(new);
			}
		}
		let with = With {
			once,
			..With::chosen(chosen)
		};
		self.give_turn_with(bot, Why::Person, answer.into(), with);
	}

	/// `given` is none when the person says no, and otherwise how many times a day.
	fn give(
		&mut self,
		bot: BotId,
		id: QuestionId,
		given: Option<Option<u32>>,
		answer: String,
		now: SystemTime,
	) {
		let mut asked: Option<Request> = None;
		self.change_talk(bot, |said| {
			for said in said.iter_mut().filter(|said| said.waits() == Some(id)) {
				change_pieces(said, |piece| {
					if let Piece::Wants(request) = piece {
						asked = Some(request.clone());
						request.given = Some(given.is_some());
						if let Some(per_day) = given {
							request.per_day = per_day;
						}
					}
				});
			}
		});
		let Some(asked) = asked else {
			return;
		};
		let several = !asked.also.is_empty();
		let asked_for = std::iter::once(asked.power).chain(asked.also);
		let abilities: Vec<Ability> = asked_for
			.filter(Power::can_be_wanted)
			.map(|power| {
				let project = power.project().filter(|_| several);
				let project = project.and_then(|project| self.data.world.project(project));
				let text = match project {
					Some(project) => format!("{} · {}", asked.title, project.name),
					None => asked.title.clone(),
				};
				let leave = match given {
					Some(per_day) => Leave::Given {
						since: now,
						// One look is many files, so reading is not counted.
						per_day: per_day.filter(|_| !matches!(power, Power::Read { .. })),
					},
					// It may go on asking each time.
					None => Leave::Ask,
				};
				Ability {
					only: given.map(|_| asked.only.clone()).unwrap_or_default(),
					request: given.map(|_| asked.id),
					..Ability::new(text, Some(power), leave)
				}
			})
			.collect();
		self.change_inside(bot, |inside| {
			for ability in abilities {
				let power = ability.power.as_ref();
				if power.is_some_and(|power| is_never(&inside.abilities, power)) {
					continue;
				}
				let mut known = inside.abilities.iter_mut();
				match known.find(|known| known.power == ability.power) {
					Some(known) if given.is_some() => *known = ability,
					Some(_) => {}
					None => inside.abilities.push(ability),
				}
			}
		});
		self.note_person(bot, answer.as_str().into(), true, now);
		self.give_turn_with(bot, Why::Person, answer.into(), With::chosen(true));
	}

	pub(crate) fn abilities(&self, bot: BotId) -> Vec<Ability> {
		self.inside(bot).all_abilities()
	}

	pub(crate) fn bot_could(&self, bot: BotId, power: &Power, now: SystemTime) -> Verdict {
		let inside = self.inside(bot);
		if let Power::AddProject { .. } = power {
			return match self.bots.once(bot) == Some(power) {
				_ if !inside.helper => Verdict::No,
				true => Verdict::YesOnce,
				false => Verdict::Ask,
			};
		}
		if let Power::BringProject { .. } | Power::UploadProject { .. } = power {
			return if inside.helper {
				Verdict::Ask
			} else {
				Verdict::No
			};
		}
		let verdict = inside.may(self.bots.once(bot), power, now);
		match self.asker_may(bot, power, now) {
			Some(asker) => verdict.most_careful(asker),
			None => verdict,
		}
	}

	pub(super) fn bot_may(&mut self, bot: BotId, power: &Power, now: SystemTime) -> Verdict {
		let day = |at: SystemTime| DateTime::<Local>::from(at).date_naive();
		let verdict = self.bot_could(bot, power, now);
		if matches!(verdict, Verdict::Yes | Verdict::YesOnce) {
			// What it does for another one counts for both.
			let asker = self.bots.asker(bot);
			for bot in std::iter::once(bot).chain(asker) {
				self.change_inside(bot, |inside| {
					inside.done.retain(|(_, at)| day(*at) == day(now));
					inside.done.push((power.clone(), now));
				});
			}
			if self.bots.once(bot) == Some(power)
				&& let Some(turn) = self.bots.turns.get_mut(&bot)
			{
				turn.with.once = None;
			}
		}
		verdict
	}

	pub(super) fn bot_opens_task(
		&mut self,
		bot: BotId,
		project: ProjectId,
		text: &str,
		because: &str,
		now: SystemTime,
	) -> (Verdict, Option<TaskId>) {
		if text.trim().is_empty() || self.data.world.project(project).is_none() {
			return (Verdict::No, None);
		}
		let power = Power::OpenTasks { project };
		if because.trim().is_empty() && self.only_for(bot, &power, now).is_some() {
			return (Verdict::Ask, None);
		}
		let verdict = self.bot_may(bot, &power, now);
		let mut opened = None;
		if matches!(verdict, Verdict::Yes | Verdict::YesOnce) {
			let writes = self.settings.roles.writes.clone();
			// It begins without taking the person there.
			opened = self.add_task(project, text, writes.agent);
			if let Some(task) = opened {
				self.start_agent_from(
					task,
					Start::DefaultBranch,
					writes.model.map(|model| model.into()),
				);
				self.add_piece(bot, Piece::Task(task), now);
				if !because.trim().is_empty() {
					self.add_piece(bot, Piece::Because(one_line(because)), now);
				}
			}
		}
		(verdict, opened)
	}

	/// Makes a bot as another one proposed it, once the person has said yes.
	fn make_bot(&mut self, new: NewBot, now: SystemTime) {
		let face = self.next_face();
		let bot = self.new_bot(new.name, new.sentence, new.hello, face, now);
		self.change_bot(bot, |bot| bot.purpose = one_line(&new.purpose));
		self.change_inside(bot, |inside| {
			inside.making = false;
			inside.abilities = new.abilities;
			inside.abilities.retain(|ability| {
				let power = ability.power.as_ref();
				ability.leave == Leave::Never || power.is_none_or(Power::can_be_wanted)
			});
			// What the person just said yes to is given from now.
			for ability in &mut inside.abilities {
				if let Leave::Given { since, .. } = &mut ability.leave {
					*since = now;
				}
			}
		});
		if let Some(job) = new.job {
			self.add_job(bot, job, now);
		}
	}

	pub(super) fn change_queued(&mut self, bot: BotId) {
		let queued = !self.bots.turns.contains_key(&bot)
			&& (self.bots.later.get(&bot)).is_some_and(|later| !later.is_empty());
		if self.inside(bot).queued != queued {
			self.change_inside(bot, |inside| inside.queued = queued);
		}
	}

	/// Goes on with what waited for a bot to end. The person goes before what is done by itself.
	pub(crate) fn start_queued(&mut self) {
		while self.bots.mind.is_some() {
			let in_harness = self.bots.in_harness.values();
			let busy = self.bots.turns.len() + in_harness.filter(|it| it.is_busy()).count();
			if busy >= usize::from(self.settings.caps.bots_at_once.max(1)) {
				return;
			}
			if self.start_in_harness() {
				continue;
			}
			let next = (self.bots.later.iter())
				.filter(|(bot, _)| !self.bots.turns.contains_key(bot))
				.filter_map(|(bot, later)| Some((*bot, later.front()?)))
				.min_by_key(|(_, later)| (matches!(later.why, Why::Job(_)), later.number))
				.map(|(bot, _)| bot);
			let Some(bot) = next else {
				return;
			};
			let later = self.bots.later.get_mut(&bot).and_then(VecDeque::pop_front);
			if let Some(later) = later {
				self.start_turn(bot, later);
			}
			self.change_queued(bot);
		}
	}

	/// Tells a bot to do something, now or when it ends what it is doing. Without a mind nobody
	/// answers.
	pub(super) fn give_turn(&mut self, bot: BotId, why: Why, text: Written) {
		self.give_turn_with(bot, why, text, With::default());
	}

	pub(super) fn give_turn_with(&mut self, bot: BotId, why: Why, text: Written, with: With) {
		if self.bots.mind.is_none() || self.data.world.bot(bot).is_none() {
			return;
		}
		if self.inside(bot).paused && !matches!(why, Why::Person | Why::Browser) {
			return;
		}
		let later = self.bots.later_of(why, text, with);
		self.bots.later.entry(bot).or_default().push_back(later);
		self.start_queued();
		self.change_queued(bot);
	}

	/// Takes out what a bot had to do, but for what is kept.
	pub(super) fn leave_later(&mut self, bot: BotId, keeps: impl Fn(&Why) -> bool) {
		let later = self.bots.later.remove(&bot).unwrap_or_default();
		let (keep, left): (VecDeque<_>, VecDeque<_>) =
			(later.into_iter()).partition(|later| keeps(&later.why));
		self.bots.later.insert(bot, keep);
		for left in left {
			self.go_on_without(bot, left.why, left.with);
		}
	}

	/// Nobody is left waiting for the answer of a bot that is not going to give it.
	fn go_on_without(&mut self, bot: BotId, why: Why, with: With) {
		if let Why::Bot(asker) = why {
			let with = with.goes_on.map(|with| *with).unwrap_or_default();
			self.give_turn_with(asker, Why::Answer(bot), "".into(), with);
		}
	}

	/// What a bot is told to do, with all it has to know about itself. There is none for a bot that
	/// is gone.
	pub(super) fn turn(
		&mut self,
		bot: BotId,
		why: Why,
		text: Written,
		with: &With,
		harness: Option<ProjectId>,
	) -> Option<Turn> {
		let row = self.data.world.bot(bot).cloned()?;
		let inside = self.inside(bot);
		let abilities = self.abilities(bot);
		let projects = projects_of(&abilities, &self.data.world);
		let memory = self.bot_memory(bot, &projects);
		let beside = inside.beside(&self.data.world);
		let source = self.source_for_bot(beside, &text);
		Some(Turn {
			bot,
			name: row.name.clone(),
			purpose: inside.purpose.clone(),
			why,
			job: with.job,
			text,
			chosen: with.chosen,
			source,
			harness,
			abilities,
			memory,
			projects: projects
				.iter()
				.filter_map(|project| self.data.world.project(*project).cloned())
				.collect(),
		})
	}

	/// What a bot with these projects has to remember.
	pub(crate) fn bot_memory(&self, bot: BotId, projects: &[ProjectId]) -> Vec<Arc<Line>> {
		let owners = [Owner::Person, Owner::Bot(bot)]
			.into_iter()
			.chain(projects.iter().map(|project| Owner::Project(*project)));
		owners
			.flat_map(|owner| self.data.bots.memory.of(owner))
			.cloned()
			.collect()
	}

	fn start_turn(&mut self, bot: BotId, later: Later) {
		if matches!(later.why, Why::Person | Why::Browser) {
			self.wake_bot(bot, SystemTime::now());
		}
		let Some(mind) = self.bots.mind() else {
			return;
		};
		let (why, text) = (later.why.clone(), later.text.clone());
		let Some(turn) = self.turn(bot, why, text, &later.with, None) else {
			return;
		};
		let number = later.number;
		self.bots.forget_failed(bot, &later);
		self.set_turn(bot, later);
		self.change_bot(bot, |bot| {
			bot.state = BotState::Working;
			bot.last = String::new();
			bot.changed_at = SystemTime::now();
		});
		mind.think(
			turn,
			Voice {
				bot,
				harness: None,
				turn: number,
				back: self.back(),
			},
		);
	}

	pub(super) fn set_turn(&mut self, bot: BotId, later: Later) {
		let Some(row) = self.data.world.bot(bot).cloned() else {
			return;
		};
		let Later {
			number,
			why,
			text,
			with,
		} = later;
		let (place, pieces) = self.goes_on_at(bot, &why).unzip();
		self.bots.turns.insert(
			bot,
			Now {
				number,
				why,
				text,
				with,
				agent: None,
				before: (row.state, row.last.clone()),
				pieces: pieces.unwrap_or_default(),
				place,
				brings: None,
				about: About::default(),
				asks: false,
			},
		);
	}

	pub(super) fn retry_bot(&mut self, bot: BotId) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot).cloned().unwrap_or_default();
		let at = talk.stopped_at();
		let failed = match self.bots.failed.remove(&bot) {
			Some((failed, _)) => failed,
			None if at.is_none_or(|at| at + 1 == talk.said.len()) => {
				self.last_asked(bot).into_iter().collect()
			}
			// It was done by itself since then.
			None => Vec::new(),
		};
		// What went wrong is over, and what it had said before stays.
		if let Some(at) = at {
			self.change_talk(bot, |said| {
				if let What::Bot { pieces } = &mut Arc::make_mut(&mut said[at]).what {
					pieces.retain(|piece| !matches!(&**piece, Piece::Trouble { .. }));
				}
			});
		}
		for Later {
			why, text, with, ..
		} in failed
		{
			self.give_turn_with(bot, why, text, with);
		}
	}

	/// The last that the person said to a bot, to do it again.
	pub(super) fn last_asked(&mut self, bot: BotId) -> Option<Later> {
		self.load_talk(bot);
		let mut said = self.data.bots.talks.get(&bot)?.said.iter().rev();
		let (text, chosen) = said.find_map(|said| match &said.what {
			What::Person { text, chosen } => Some((text.clone(), *chosen)),
			What::Bot { .. } => None,
		})?;
		Some(self.bots.later_of(Why::Person, text, With::chosen(chosen)))
	}

	/// Goes on with the bots that were waiting for the person to sign in.
	pub(crate) fn retry_signed_out_bots(&mut self, agent: Agent) {
		self.retry_failed(|why| *why == Snag::SignedOut { agent });
	}

	/// Goes on with what could not be done for one of these reasons, also of a harness. What had already
	/// opened or made something waits for the person, who sees it.
	pub(super) fn retry_failed(&mut self, is_over: impl Fn(&Snag) -> bool) {
		let failed = self.bots.failed.iter();
		let bots = failed.filter(|(bot, (failed, why))| {
			is_over(why)
				&& !self.inside(**bot).paused
				&& !failed.iter().any(|failed| failed.with.acted)
		});
		for bot in bots.map(|(bot, _)| *bot).collect::<Vec<_>>() {
			self.retry_bot(bot);
		}
		self.retry_failed_harnesses(is_over);
	}

	/// Something a bot says, in the turn that has that number.
	pub(super) fn hear_bot(&mut self, bot: BotId, number: u64, heard: Heard, now: SystemTime) {
		if !self.bots.is_turn(bot, number) {
			return;
		}
		match heard {
			Heard::Text(text) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				if let Some(Piece::Text(said)) = turn.pieces.last_mut().map(Arc::make_mut) {
					said.push_str(&text);
				} else {
					// A gap is only needed between words.
					let text = text.trim_start();
					if text.is_empty() {
						return;
					}
					turn.pieces.push(Arc::new(Piece::Text(text.into())));
				}
				self.write_turn(bot, now);
			}
			Heard::Doing(doing) => self.change_bot(bot, |bot| bot.last = one_line(&doing)),
			Heard::Did {
				text,
				seconds,
				command,
				good,
			} => {
				if let Some(line) = command.clone() {
					self.change_inside(bot, |inside| {
						inside.commands.push(Ran {
							line,
							good,
							at: now,
						});
						let extra = inside.commands.len().saturating_sub(Ran::MOST);
						inside.commands.drain(..extra);
					});
				}
				let did = Did {
					text,
					seconds,
					command,
					good,
				};
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				match turn.pieces.last_mut().map(Arc::make_mut) {
					Some(Piece::Steps(steps) | Piece::Browser(steps)) => steps.did.push(did),
					_ => turn
						.pieces
						.push(Arc::new(Piece::Steps(Steps { did: vec![did] }))),
				}
				self.write_turn(bot, now);
			}
			Heard::Show(piece) => {
				if matches!(
					piece,
					Piece::Finding(_) | Piece::Rows(_) | Piece::Chart(_) | Piece::Pictures { .. }
				) {
					self.add_piece(bot, piece, now);
				}
			}
			Heard::Question {
				options,
				power,
				job,
				bot: new,
				agent,
			} => {
				let id = self.next_question(bot);
				let question = Piece::Question(Choices {
					id,
					options,
					power,
					job,
					bot: new.filter(|_| self.inside(bot).helper),
					agent: agent.filter(|_| self.inside(bot).helper),
					answer: None,
				});
				self.ask_person(bot, question, now);
			}
			Heard::Wants {
				title,
				only,
				power,
				also,
				per_day,
				options,
			} => {
				let inside = self.inside(bot);
				let mut powers = std::iter::once(power)
					.chain(also)
					.filter(|power| power.can_be_wanted() && !is_never(&inside.abilities, power));
				let Some(power) = powers.next() else {
					return;
				};
				let also = powers.collect();
				let id = self.next_question(bot);
				let request = Piece::Wants(Request {
					id,
					title,
					only,
					power,
					also,
					per_day,
					options,
					given: None,
				});
				self.ask_person(bot, request, now);
			}
			Heard::Brings { title, detail, see } => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.brings = Some(Brings {
					title,
					detail,
					see,
					question: None,
					tasks: Vec::new(),
					at: now,
				});
			}
			Heard::About(tasks, see) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.about = About { tasks, see };
			}
			Heard::Measured(measure) => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.with.measured = Some(measure);
			}
			Heard::WentBad => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.with.bad = true;
			}
			Heard::Remember {
				text,
				of_person,
				line,
			} => {
				let owner = match of_person {
					true => Owner::Person,
					false => Owner::Bot(bot),
				};
				let memory = Arc::make_mut(&mut self.data.bots.memory);
				let line = line.filter(|line| memory.of(owner).any(|known| known.id == *line));
				let kept = memory.learn(owner, line, &text, Source::Bot(bot), now);
				if let Ok(kept) = kept {
					self.tell_memory();
					if let super::Learnt::Kept(_) = kept {
						self.add_piece(bot, Piece::Remembers(one_line(&text)), now);
					}
				}
			}
			Heard::Because(why) => {
				let why = Arc::new(Piece::Because(one_line(&why)));
				// Once is enough for all that it does for the same.
				if !self.bots.turns[&bot].pieces.contains(&why) {
					self.add_piece(bot, Piece::clone(&why), now);
				}
			}
			Heard::NewJob(job) => {
				let name = job.name.clone();
				if self.add_job(bot, job, now) {
					self.add_piece(bot, Piece::NewJob(name), now);
				}
			}
			Heard::AboutMe {
				name,
				purpose,
				sentence,
				never,
			} => {
				// Once it is made, only the person changes what it is.
				if self.inside(bot).making {
					self.change_inside(bot, |inside| {
						inside.introduced = true;
						inside.leave_out(never, now);
					});
					self.change_bot_itself(bot, Some(name), Some(sentence), None);
					self.change_bot(bot, |bot| bot.purpose = one_line(&purpose));
				}
			}
			Heard::AskBot {
				bot: other,
				about,
				text,
			} => self.ask_other_bot(bot, other, about, text, now),
			Heard::Browser(browser) => {
				let inside = self.inside(bot);
				let known = (inside.browser.as_ref())
					.is_some_and(|known| Arc::ptr_eq(&known.page, &browser.page));
				if !known {
					self.change_inside(bot, |inside| inside.browser = Some(browser));
				}
				let mut pieces = self.bots.turns[&bot].pieces.iter();
				if !pieces.any(|piece| matches!(&**piece, Piece::Browser(_))) {
					self.add_piece(bot, Piece::Browser(Steps::default()), now);
				}
			}
			Heard::NeedsBrowser => {
				self.change_browser(bot, |browser| browser.awaited = true);
				// They may have given it back before this was heard.
				self.go_on_with_browser(bot);
			}
			Heard::GivesBrowser => {
				if self.inside(bot).browser.is_some() {
					self.give_browser(bot, Control::Person);
					self.change_browser(bot, |browser| browser.awaited = true);
					let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
					turn.asks = true;
				}
				self.end_turn(bot, now);
			}
			Heard::Model { agent, name } => {
				let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
				turn.agent = Some(agent);
				self.name_model(bot, agent, name);
			}
			Heard::Done => {
				let turn = &self.bots.turns[&bot];
				if turn.is_talk() && turn.pieces.is_empty() {
					// The person would wait for an answer that does not come.
					self.fail_turn(bot, Snag::Other, String::new(), now);
				} else {
					self.end_turn(bot, now);
				}
			}
			Heard::Failed(detail) => self.fail_turn(bot, Snag::Other, detail, now),
			Heard::Stuck { why, detail } => self.fail_turn(bot, why, detail, now),
		}
	}

	pub(super) fn name_model(&mut self, bot: BotId, agent: Agent, name: String) {
		let agent = Some(agent);
		let inside = self.inside(bot);
		let model = match name.is_empty() {
			true => inside.model.clone().filter(|_| inside.agent == agent),
			false => Some(name),
		};
		if (inside.agent, &inside.model) != (agent, &model) {
			self.change_inside(bot, |inside| (inside.agent, inside.model) = (agent, model));
		}
	}

	pub(super) fn fail_turn(&mut self, bot: BotId, why: Snag, detail: String, now: SystemTime) {
		self.load_talk(bot);
		let talk = self.data.bots.talks.get(&bot);
		let last = talk.and_then(|talk| talk.said.last()?.trouble());
		// A task that is done every hour would say every hour that nobody is signed in.
		let known = why != Snag::Other && last == Some(&why);
		let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
		turn.with.bad = true;
		let failed = Later {
			number: turn.number,
			why: turn.why.clone(),
			text: turn.text.clone(),
			with: With {
				bad: false,
				acted: turn.has_acted(),
				..turn.with.clone()
			},
		};
		let is_known = known && (turn.with.job.is_some() || why == Snag::Cut);
		// Who asked for it goes on without it, and would not expect an answer later.
		if !matches!(turn.why, Why::Bot(_)) {
			self.bots.keep_failed(bot, failed, why.clone());
		}
		if !is_known {
			self.add_piece(bot, Piece::Trouble { why, detail }, now);
		}
		self.end_turn(bot, now);
	}

	fn next_question(&mut self, bot: BotId) -> QuestionId {
		let mut id = 0;
		self.change_inside(bot, |inside| {
			inside.last += 1;
			id = inside.last;
		});
		QuestionId(id)
	}

	fn ask_person(&mut self, bot: BotId, piece: Piece, now: SystemTime) {
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			turn.asks = true;
		}
		self.add_piece(bot, piece, now);
		self.end_turn(bot, now);
	}

	pub(crate) fn add_piece(&mut self, bot: BotId, piece: Piece, now: SystemTime) {
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			turn.pieces.push(Arc::new(piece));
			self.write_turn(bot, now);
		}
	}

	/// Shows what a bot has said so far, when the person is who it talks to. What comes of a task is
	/// shown whole at its end, and what it tells another bot is in the conversation of that one.
	pub(super) fn write_turn(&mut self, bot: BotId, now: SystemTime) {
		if self.bots.turns.get(&bot).is_some_and(Now::is_talk) {
			self.put_turn(bot, now);
		}
	}

	fn put_turn(&mut self, bot: BotId, now: SystemTime) {
		if !self.load_talk(bot) {
			return;
		}
		let Some(turn) = self.bots.turns.get_mut(&bot) else {
			return;
		};
		let pieces = turn.pieces.clone();
		let said = &mut Arc::make_mut(self.data.bots.talks.entry(bot).or_default()).said;
		match turn.place.and_then(|place| said.get_mut(place)) {
			Some(said) => Arc::make_mut(said).what = What::Bot { pieces },
			None => {
				turn.place = Some(said.len());
				said.push(Arc::new(Said {
					at: now,
					what: What::Bot { pieces },
				}));
			}
		}
		self.tell_talk(bot);
	}

	fn end_turn(&mut self, bot: BotId, now: SystemTime) {
		let Some(turn) = self.bots.turns.get(&bot) else {
			return;
		};
		match turn.why.clone() {
			Why::Bot(asker) => {
				let turn = self.bots.turns.remove(&bot).expect("it is there");
				let acted = turn.has_acted();
				// What it did for another is its own doing, and the person sees it where it speaks.
				let did = turn.pieces.iter();
				let did = did.filter(|it| matches!(***it, Piece::Task(_) | Piece::Because(_)));
				let pieces: Vec<_> = did.cloned().collect();
				if !pieces.is_empty() {
					self.change_talk(bot, |said| {
						said.push(Arc::new(Said {
							at: now,
							what: What::Bot { pieces },
						}));
					});
				}
				let answer = Said {
					at: now,
					what: What::Bot {
						pieces: turn.pieces,
					},
				}
				.words();
				let (state, last) = turn.before;
				self.change_bot(bot, |bot| {
					bot.state = state;
					bot.last = last;
				});
				self.add_answer(asker, bot, &answer);
				let mut with = turn.with.goes_on.map(|with| *with).unwrap_or_default();
				with.acted |= acted;
				self.give_turn_with(asker, Why::Answer(bot), answer.into(), with);
			}
			_ => match turn.with.job {
				Some(job) => {
					let news = self.end_job(bot, job, now);
					if !self.bots.turns[&bot].pieces.is_empty() {
						self.put_turn(bot, now);
					}
					self.settle(bot, news, now);
				}
				None => self.settle(bot, true, now),
			},
		}
		self.keep_paused();
		self.start_queued();
	}

	/// Writes down how a task went, and says whether the person has to hear about it.
	fn end_job(&mut self, bot: BotId, id: JobId, now: SystemTime) -> bool {
		let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
		let run = Run {
			at: now,
			good: !turn.with.bad,
			value: turn.with.measured.take(),
		};
		let asks = turn.asks;
		let mut news = asks;
		let mut chart = None;
		let measured = run.value.is_some();
		self.change_job(bot, id, |job| {
			news |= job.is_news(&run);
			job.runs.insert(0, run);
			job.runs.truncate(Job::RUNS);
			if job.view == View::Chart && measured {
				chart = Some(job.chart());
			}
		});
		if let Some(chart) = chart {
			let turn = self.bots.turns.get_mut(&bot).expect("it is this turn");
			turn.pieces.push(Arc::new(Piece::Chart(chart)));
		}
		self.cut_to_view(bot, id);
		news
	}

	fn cut_to_view(&mut self, bot: BotId, id: JobId) {
		let inside = self.inside(bot);
		let Some(job) = inside.jobs.iter().find(|job| job.id == id) else {
			return;
		};
		if let Some(turn) = self.bots.turns.get_mut(&bot) {
			view::cut(&mut turn.pieces, job.view, turn.asks, &mut turn.brings);
		}
	}

	/// Leaves a bot as it is after saying something.
	fn settle(&mut self, bot: BotId, news: bool, now: SystemTime) {
		let turn = self.bots.turns.remove(&bot).expect("it is this turn");
		if turn.pieces.is_empty() {
			let (state, last) = turn.before;
			self.change_bot(bot, |bot| {
				bot.state = state;
				bot.last = last;
			});
			return;
		}
		let said = Said {
			at: now,
			what: What::Bot {
				pieces: turn.pieces,
			},
		};
		let words = said.words();
		let asks = turn.asks.then(|| said.waits()).flatten();
		let mut last = match asks {
			Some(_) => last_question(&words),
			None => first_sentence(&words),
		};
		// Why it could not go on has no words, and neither has what it only shows.
		if last.is_empty() {
			let inside = self.inside(bot);
			let job = (inside.jobs.iter()).find(|job| Some(job.id) == turn.with.job);
			last = job.map_or(turn.before.1, |job| job.name.clone());
		}
		let open = self.bots.open.values().any(|open| *open == bot);
		if turn.asks || news && !open {
			let question = asks.map(|id| (id, options(&said)));
			let brings = turn.brings.unwrap_or_else(|| Brings {
				title: last.clone(),
				detail: String::new(),
				question: None,
				see: None,
				tasks: Vec::new(),
				at: now,
			});
			let brings = Brings { question, ..brings };
			let brings = match &said.what {
				What::Bot { pieces } => self.with_about(brings, turn.about, pieces),
				_ => brings,
			};
			self.change_inside(bot, |inside| inside.brings = Some(brings));
		}
		self.change_bot(bot, |bot| {
			bot.last = last;
			bot.changed_at = now;
			bot.state = if turn.asks {
				BotState::Waiting
			} else if news && !open {
				BotState::News
			} else {
				BotState::Calm
			};
		});
	}

	fn ask_other_bot(
		&mut self,
		bot: BotId,
		other: BotId,
		about: String,
		text: String,
		now: SystemTime,
	) {
		let may = self.bots.asks_others(bot) && bot != other && !self.inside(other).paused;
		if !may || self.data.world.bot(other).is_none() {
			return;
		}
		let asked = Piece::Asked(Asked {
			bot: other,
			said: vec![(bot, one_line(&text))],
		});
		self.add_piece(bot, asked, now);
		for (bot, friend) in [(bot, other), (other, bot)] {
			self.change_inside(bot, |inside| {
				inside.friends.retain(|known| known.bot != friend);
				inside.friends.insert(
					0,
					Friend {
						bot: friend,
						about: about.clone(),
						at: now,
					},
				);
			});
		}
		// What it has said so far stays, and it goes on when the other answers.
		if let Some(job) = self.bots.turns[&bot].with.job {
			self.cut_to_view(bot, job);
			self.put_turn(bot, now);
		}
		let turn = self.bots.turns.remove(&bot).expect("it is this turn");
		self.change_bot(bot, |bot| bot.state = turn.before.0);
		let goes_on = With {
			job: turn.with.job,
			acted: turn.has_acted(),
			measured: turn.with.measured,
			bad: turn.with.bad,
			asked: turn.with.asked + 1,
			..With::default()
		};
		let with = With {
			goes_on: Some(Box::new(goes_on)),
			..With::default()
		};
		self.give_turn_with(other, Why::Bot(bot), text.into(), with);
	}

	fn add_answer(&mut self, asker: BotId, other: BotId, answer: &str) {
		self.change_talk(asker, |said| {
			let asked = said.iter_mut().rev().find(|said| {
				matches!(&said.what, What::Bot { pieces } if pieces
					.iter()
					.any(|piece| matches!(&**piece, Piece::Asked(asked) if asked.bot == other)))
			});
			if let Some(said) = asked {
				change_pieces(said, |piece| {
					if let Piece::Asked(asked) = piece
						&& asked.bot == other
						&& asked.said.len() == 1
						&& !answer.is_empty()
					{
						asked.said.push((other, answer.to_owned()));
					}
				});
			}
		});
	}

	pub(super) fn add_job(&mut self, bot: BotId, new: NewJob, now: SystemTime) -> bool {
		if new.name.trim().is_empty() {
			return false;
		}
		self.change_inside(bot, |inside| {
			inside.last += 1;
			let mut job = Job {
				id: JobId(inside.last),
				name: one_line(&new.name),
				what: new.what,
				when: new.when,
				view: new.view,
				tells: new.tells,
				on: true,
				next: None,
				runs: new.runs,
			};
			job.runs.truncate(Job::RUNS);
			job.next = next(&job, now).filter(|_| !inside.paused);
			inside.jobs.push(Arc::new(job));
		});
		self.set_clock();
		true
	}

	pub(super) fn change_job(&mut self, bot: BotId, id: JobId, change: impl FnOnce(&mut Job)) {
		self.change_inside(bot, |inside| {
			if let Some(job) = inside.jobs.iter_mut().find(|job| job.id == id) {
				let job = Arc::make_mut(job);
				change(job);
				job.next = job.next.filter(|_| !inside.paused);
			}
		});
		self.set_clock();
	}

	fn run_job(&mut self, bot: BotId, id: JobId) {
		if let Some(tally) = self.tally_of(bot, id) {
			let now = SystemTime::now();
			return self.tell_waiting(bot, id, &tally, now);
		}
		// One that takes longer than what is between its times is not done twice at once.
		if self.bots.is_at_job(bot, id) {
			return;
		}
		if let Some((why, text, with)) = self.job_turn(bot, id) {
			self.give_turn_with(bot, why, text, with);
		}
	}

	pub(super) fn job_turn(&self, bot: BotId, id: JobId) -> Option<(Why, Written, With)> {
		let inside = self.inside(bot);
		let job = inside.jobs.iter().find(|job| job.id == id)?;
		let with = With {
			job: Some(id),
			..With::default()
		};
		Some((Why::Job(id), job.what.as_str().into(), with))
	}

	/// Does what is due, once each however many times it was missed.
	pub(super) fn run_due(&mut self, now: SystemTime) {
		if let Some(clock) = &mut self.bots.clock {
			clock.rang();
		}
		let due: Vec<(BotId, JobId)> = self
			.data
			.world
			.bots
			.iter()
			.flat_map(|bot| {
				let inside = self.inside(bot.id);
				let due = inside
					.jobs
					.iter()
					.filter(|job| job.on && job.next.is_some_and(|at| at <= now));
				due.map(|job| (bot.id, job.id)).collect::<Vec<_>>()
			})
			.collect();
		for (bot, id) in due {
			if self.bots.mind.is_none() && self.tally_of(bot, id).is_none() {
				continue;
			}
			self.change_job(bot, id, |job| job.next = next(job, now));
			self.run_job(bot, id);
		}
		self.set_clock();
	}

	/// With nobody to do them, the tasks wait until there is.
	pub(super) fn set_clock(&mut self) {
		let thinks = self.bots.mind.is_some();
		let next = self
			.data
			.bots
			.insides
			.iter()
			.flat_map(|(bot, inside)| inside.jobs.iter().map(|job| (*bot, job)))
			.filter(|(bot, job)| job.on && (thinks || self.tally_of(*bot, job.id).is_some()))
			.filter_map(|(_, job)| job.next)
			.min();
		if let Some(clock) = &mut self.bots.clock {
			clock.set(next);
		}
	}
}

impl Ran {
	const MOST: usize = 100;
}

impl Job {
	/// The last two weeks of something it does each day, or as many times of what it does more often.
	const SHOWN: usize = 14;

	pub fn chart(&self) -> Chart {
		let points = self.runs.iter().take(Self::SHOWN).filter_map(|run| {
			Some(Point {
				at: run.at,
				value: run.value.clone()?,
			})
		});
		let mut points: Vec<_> = points.collect();
		points.reverse();
		Chart {
			title: self.name.clone(),
			points,
			limit: match &self.tells {
				Tells::Over(limit) => Some(limit.clone()),
				_ => None,
			},
		}
	}
}

pub(super) fn next(job: &Job, after: SystemTime) -> Option<SystemTime> {
	let after = DateTime::<Local>::from(after);
	job.when.next(&after).map(SystemTime::from)
}

pub(super) fn change_pieces(said: &mut Arc<Said>, mut change: impl FnMut(&mut Piece)) {
	if let What::Bot { pieces } = &mut Arc::make_mut(said).what {
		for piece in pieces {
			// Only what differs becomes a new `Arc`, so what is the same is not drawn again.
			let mut changed = (**piece).clone();
			change(&mut changed);
			if changed != **piece {
				*piece = Arc::new(changed);
			}
		}
	}
}

/// The answers that can be given without seeing the conversation. What a yes lets it do or makes is only
/// seen there.
fn options(said: &Said) -> Vec<String> {
	let What::Bot { pieces } = &said.what else {
		return Vec::new();
	};
	let options = pieces.iter().find_map(|piece| match &**piece {
		Piece::Question(question) => (!grants(question)).then(|| question.options.clone()),
		_ => None,
	});
	options.unwrap_or_default()
}

fn one_line(text: &str) -> String {
	text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Up to the first full stop, without it.
pub(super) fn first_sentence(text: &str) -> String {
	let text = one_line(text);
	let end = text
		.char_indices()
		.find(|(at, letter)| {
			let rest = &text[at + letter.len_utf8()..];
			matches!(letter, '.' | '?' | '!' | '…') && (rest.is_empty() || rest.starts_with(' '))
		})
		.map_or(text.len(), |(at, letter)| {
			at + if letter == '.' { 0 } else { letter.len_utf8() }
		});
	text[..end].to_owned()
}

/// The last thing it asks, which is what the person has to answer.
fn last_question(text: &str) -> String {
	let text = one_line(text);
	let Some(end) = text.rfind('?') else {
		return first_sentence(&text);
	};
	let before = &text[..end];
	let start = before
		.rfind('¿')
		.or_else(|| {
			let stop = before.rfind(['.', '!', '?', ':'])?;
			Some(stop + 1)
		})
		.unwrap_or(0);
	text[start..=end].trim().to_owned()
}

/// What fits beside a name.
fn in_short(text: &str) -> String {
	const LETTERS: usize = 40;
	let text = first_sentence(text);
	if text.chars().count() <= LETTERS {
		return text;
	}
	let cut: String = text.chars().take(LETTERS).collect();
	let whole = cut
		.rsplit_once(' ')
		.map_or(cut.as_str(), |(words, _)| words);
	format!("{whole}…")
}

#[cfg(test)]
mod words {
	use super::*;

	#[test]
	fn a_row_says_the_first_sentence_or_the_question() {
		assert_eq!(
			first_sentence("Ha bajado a 62.50 €. Es lo más bajo."),
			"Ha bajado a 62.50 €"
		);
		assert_eq!(
			first_sentence("¿Por dónde empezamos? Dime"),
			"¿Por dónde empezamos?"
		);
		assert_eq!(
			last_question("Está en la 4.2.1. ¿Abro una tarea para subirla?"),
			"¿Abro una tarea para subirla?"
		);
		assert_eq!(last_question("It is fixed. Shall I? "), "Shall I?");
		assert_eq!(last_question("No lo sé"), "No lo sé");
	}

	#[test]
	fn what_is_beside_a_name_is_short() {
		assert_eq!(
			in_short("Contar cada semana lo que cambia en mis proyectos, con capturas"),
			"Contar cada semana lo que cambia en mis…"
		);
	}
}
