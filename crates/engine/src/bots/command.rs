//! What the window asks about the bots, and what each thing it asks does.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{
	Ability, Choices, Control, Face, Go, Held, Hold, Keeps, Leave, NewBot, NewJob, Owner, Piece,
	Power, Request, Said, Source, Talk, Tells, View, Voice, What, Why,
	bring::says_yes,
	is_never,
	job::next,
	mornings::Morning,
	state::{With, change_pieces},
	words::{in_short, one_line},
};
use crate::{
	Bot, BotId, BotState, JobId, LineId, QuestionId, Role, SpecialistId, Written,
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

impl State {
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

	/// Gives the browser of a bot to the person, or back to the bot.
	pub(super) fn give_browser(&mut self, bot: BotId, control: Control) {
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

	pub(super) fn go_on_with_browser(&mut self, bot: BotId) {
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

	pub(super) fn change_bot_itself(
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
}
