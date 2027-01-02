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
	Ability, Brings, Browser, Inside, Measure, Memory, Mind, Owner, Piece, Power, Ran, Said, Snag,
	Verdict, What, Why, about::About, clock::Clock, in_harness::InHarness, keep, words::one_line,
};
use crate::{
	Agent, Bot, BotId, BotState, JobId, ProjectId, Start, TaskId, Update, Written, clients::Viewer,
	engine::State,
};

/// What the engine knows of the bots besides what is kept.
#[derive(Default)]
pub(crate) struct Bots {
	pub(super) mind: Option<Arc<dyn Mind>>,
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
	pub(super) open: HashMap<Viewer, BotId>,
	pub(super) clock: Option<Clock>,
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
	pub(super) before: (BotState, String),
	pub(super) pieces: Vec<Arc<Piece>>,
	/// Where in the conversation it is being written.
	pub(super) place: Option<usize>,
	pub(super) brings: Option<Brings>,
	pub(super) about: About,
	/// It waits for the person.
	pub(super) asks: bool,
}

impl With {
	pub(super) fn chosen(chosen: bool) -> Self {
		Self {
			chosen,
			..Self::default()
		}
	}
}

impl Now {
	/// The person hears it as it is said. What comes of a task is shown whole at its end.
	pub(super) fn is_talk(&self) -> bool {
		self.why.is_talk() && self.with.job.is_none()
	}

	/// Whether doing it again could do something twice.
	pub(super) fn has_acted(&self) -> bool {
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
	pub(super) fn forget_failed(&mut self, bot: BotId, next: &Later) {
		let Some((failed, _)) = self.failed.get_mut(&bot) else {
			return;
		};
		failed.retain(|it| next.with.job.is_some() && it.with.job != next.with.job);
		if failed.is_empty() {
			self.failed.remove(&bot);
		}
	}

	/// Whether a bot does one of its tasks, or is going to, or waits for another bot to go on with it.
	pub(super) fn is_at_job(&self, bot: BotId, id: JobId) -> bool {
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

	pub(super) fn change_browser(&mut self, bot: BotId, change: impl FnOnce(&mut Browser)) {
		if self.inside(bot).browser.is_some() {
			self.change_inside(bot, |inside| {
				if let Some(browser) = &mut inside.browser {
					change(browser);
				}
			});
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

	/// What was learnt about a project goes with it.
	pub(crate) fn forget_project(&mut self, project: ProjectId) {
		let owner = Owner::Project(project);
		if Arc::make_mut(&mut self.data.bots.memory).drop_owner(owner) {
			self.tell_memory();
		}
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
}

impl Ran {
	pub(super) const MOST: usize = 100;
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
