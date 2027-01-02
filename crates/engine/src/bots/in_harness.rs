//! The conversation where the harness of a project is made. Who answers in it is the bot that comes
//! with Astreo, apart from what the person says to it in its own.

use std::{collections::VecDeque, sync::Arc, time::SystemTime};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Heard, Snag, Voice, Why, keep, state::With};
use crate::{Agent, BotId, Conversation, Entry, ProjectId, Update, Written, engine::State};

/// What goes on in one of them, besides what was said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Helping {
	#[default]
	Idle,
	/// `doing` is what it is at, in a few words, or nothing.
	Thinking { doing: String },
	/// `detail` is what went wrong, for a log.
	Stuck { why: Snag, detail: String },
}

#[derive(Default)]
pub(crate) struct InHarness {
	turn: Option<u64>,
	/// Who it thinks with in this turn, once it is known.
	agent: Option<Agent>,
	/// What the person said that has no answer yet.
	later: VecDeque<Written>,
	/// What it was answering, for when the person tries again.
	asked: Written,
	/// It has said something in this turn, and goes on after that.
	writing: bool,
	now: Helping,
	/// As it was last written in the database.
	saved: Option<Arc<Conversation>>,
	/// It could not be read, and nothing writes over it.
	unreadable: bool,
	/// The last time it could not be written, and the window was told.
	failing: bool,
}

impl InHarness {
	pub(super) fn is_busy(&self) -> bool {
		self.turn.is_some()
	}

	pub(super) fn turn(&self) -> Option<u64> {
		self.turn
	}

	/// What tells apart one moment of [`Self::left`] from another.
	pub(super) fn mark(&self) -> Option<(u64, usize)> {
		let stuck = matches!(self.now, Helping::Stuck { .. });
		let waits = self.later.len() * 2 + usize::from(stuck);
		(self.is_busy() || waits > 0).then(|| (self.turn.unwrap_or_default(), waits))
	}

	/// What the person said that has no answer, and why when it could not have one.
	pub(super) fn left(&self) -> impl Iterator<Item = (Written, Option<Snag>)> {
		let why = match &self.now {
			Helping::Stuck { why, .. } => Some(why.clone()),
			_ => None,
		};
		let asked = (self.is_busy() || why.is_some()).then(|| (self.asked.clone(), why));
		let later = self.later.iter().map(|text| (text.clone(), None));
		asked.into_iter().chain(later)
	}

	pub(super) fn working_agent(&self) -> Option<Agent> {
		self.agent.filter(|_| self.is_busy())
	}
}

impl State {
	pub(super) fn load_harness_talks(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let read = || {
			let mut query = store
				.db()
				.prepare("SELECT project, content FROM harness_talk")?;
			let mut rows = query.query([])?;
			let mut talks = Vec::new();
			while let Some(row) = rows.next()? {
				let talk = keep::content(row);
				let talk = talk.and_then(|text| keep::from_json::<Conversation>(&text));
				talks.push((ProjectId(row.get(0)?), talk));
			}
			Ok::<_, crate::StoreError>(talks)
		};
		match read() {
			Ok(talks) => {
				for (project, talk) in talks {
					if self.data.world.project(project).is_none() {
						continue;
					}
					let harness = self.bots.in_harness.entry(project).or_default();
					match talk {
						Ok(talk) => {
							let talk = Arc::new(talk);
							harness.saved = Some(talk.clone());
							self.data.harness_talks.insert(project, talk);
						}
						Err(error) => {
							harness.unreadable = true;
							self.tell(Update::Failed(error.into()));
						}
					}
				}
			}
			Err(error) => {
				for project in &self.data.world.projects {
					let harness = self.bots.in_harness.entry(project.id).or_default();
					harness.unreadable = true;
				}
				self.tell(Update::Failed(error.into()));
			}
		}
		self.tell_harness_talks();
	}

	/// Writes the ones that changed, but for what is still being said.
	pub(super) fn save_harness_talks(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let mut failed = None;
		for (project, talk) in &self.data.harness_talks {
			let harness = self.bots.in_harness.entry(*project).or_default();
			let known = harness
				.saved
				.as_ref()
				.is_some_and(|it| Arc::ptr_eq(it, talk));
			if known || harness.writing || harness.unreadable {
				continue;
			}
			let written = store.db().execute(
				"INSERT OR REPLACE INTO harness_talk (project, content) VALUES (?1, ?2)",
				params![project.0, keep::to_json(&**talk)],
			);
			// It is tried again after the next message, and told once.
			match written {
				Ok(_) => (harness.saved, harness.failing) = (Some(talk.clone()), false),
				Err(error) if !std::mem::replace(&mut harness.failing, true) => {
					failed = Some(error);
				}
				Err(_) => {}
			}
		}
		if let Some(error) = failed {
			self.tell(Update::Failed(crate::StoreError::from(error).into()));
		}
	}

	/// With the project, all that was said of it.
	pub(crate) fn forget_harness_talk(&mut self, project: ProjectId) {
		self.stop_of_harness(project);
		self.data.harness_talks.remove(&project);
		self.bots.in_harness.remove(&project);
		if let Some(store) = &self.store
			&& let Err(error) = store
				.db()
				.execute("DELETE FROM harness_talk WHERE project = ?1", [project.0])
		{
			self.tell(Update::Failed(crate::StoreError::from(error).into()));
		}
	}

	/// The person says something in the conversation where the harness of a project is made.
	pub(crate) fn say_of_harness(&mut self, project: ProjectId, text: Written) {
		let text = text.trimmed();
		if text.is_empty() || self.data.world.project(project).is_none() {
			return;
		}
		if let Some(helper) = self.helper() {
			self.wake_bot(helper, SystemTime::now());
		}
		self.add_to_harness_talk(project, Entry::Person { text: text.clone() });
		let harness = self.bots.in_harness.entry(project).or_default();
		harness.later.push_back(text);
		self.start_queued();
	}

	pub(crate) fn add_to_harness_talk(&mut self, project: ProjectId, entry: Entry) {
		let talk = self.data.harness_talks.entry(project).or_default();
		Arc::make_mut(talk).entries.push(Arc::new(entry));
		let talk = talk.clone();
		if let Some(harness) = self.bots.in_harness.get_mut(&project) {
			harness.writing = false;
		}
		self.tell(Update::HarnessTalk(project, talk));
	}

	/// Who answers, if there is one to think for it.
	fn helper(&self) -> Option<BotId> {
		self.bots.mind()?;
		let mut bots = self.data.world.bots.iter().map(|bot| bot.id);
		bots.find(|bot| self.inside(*bot).helper)
	}

	/// Begins with the first of what the person said, if nobody is at it. False when there is none.
	pub(super) fn start_in_harness(&mut self) -> bool {
		let (Some(helper), Some(mind)) = (self.helper(), self.bots.mind()) else {
			return false;
		};
		let waiting = (self.bots.in_harness.iter_mut())
			.filter(|(_, harness)| !harness.is_busy())
			.find_map(|(project, harness)| Some((*project, harness.later.pop_front()?)));
		let Some((project, text)) = waiting else {
			return false;
		};
		self.bots.count += 1;
		let number = self.bots.count;
		let with = With::default();
		let Some(turn) = self.turn(helper, Why::Person, text.clone(), &with, Some(project)) else {
			return false;
		};
		let harness = self.bots.in_harness.entry(project).or_default();
		harness.turn = Some(number);
		harness.agent = None;
		harness.writing = false;
		harness.asked = text;
		self.tell_helping(
			project,
			Helping::Thinking {
				doing: String::new(),
			},
		);
		mind.think(
			turn,
			Voice {
				bot: helper,
				harness: Some(project),
				turn: number,
				back: self.back(),
			},
		);
		true
	}

	/// For somebody that has just come.
	pub(crate) fn tell_helpings(&self) {
		for (project, harness) in &self.bots.in_harness {
			self.tell(Update::Helping(*project, harness.now.clone()));
		}
	}

	fn tell_helping(&mut self, project: ProjectId, now: Helping) {
		if let Some(harness) = self.bots.in_harness.get_mut(&project)
			&& harness.now != now
		{
			harness.now = now.clone();
			self.tell(Update::Helping(project, now));
		}
	}

	pub(super) fn hear_of_harness(&mut self, project: ProjectId, turn: u64, heard: Heard) {
		if !self.bots.is_harness_turn(project, turn) {
			return;
		}
		match heard {
			Heard::Text(text) => {
				let writing = (self.bots.in_harness.get(&project)).is_some_and(|it| it.writing);
				if !writing {
					let text = text.trim_start().to_owned();
					if text.is_empty() {
						return;
					}
					self.add_to_harness_talk(project, Entry::Agent { text });
				} else if let Some(talk) = self.data.harness_talks.get_mut(&project) {
					if let Some(Entry::Agent { text: said }) =
						(Arc::make_mut(talk).entries.last_mut()).map(Arc::make_mut)
					{
						said.push_str(&text);
					}
					let talk = talk.clone();
					self.tell(Update::HarnessTalk(project, talk));
				}
				if let Some(harness) = self.bots.in_harness.get_mut(&project) {
					harness.writing = true;
				}
				self.tell_helping(
					project,
					Helping::Thinking {
						doing: String::new(),
					},
				);
			}
			Heard::Model { agent, name } => {
				if let Some(harness) = self.bots.in_harness.get_mut(&project) {
					harness.agent = Some(agent);
				}
				if let Some(talk) = self.data.harness_talks.get_mut(&project)
					&& !name.is_empty()
					&& talk.model != name
				{
					Arc::make_mut(talk).model.clone_from(&name);
					let talk = talk.clone();
					self.tell(Update::HarnessTalk(project, talk));
				}
				if let Some(helper) = self.helper() {
					self.name_model(helper, agent, name);
				}
			}
			Heard::Doing(doing) => self.tell_helping(project, Helping::Thinking { doing }),
			Heard::Done => {
				let talk = self.data.harness_talks.get(&project);
				let last = talk.and_then(|talk| talk.entries.last());
				let now = match last.is_some_and(|last| matches!(**last, Entry::Person { .. })) {
					true => Helping::Stuck {
						why: Snag::Other,
						detail: String::new(),
					},
					false => Helping::Idle,
				};
				self.end_in_harness(project, now);
			}
			Heard::Failed(detail) => {
				let why = Snag::Other;
				self.end_in_harness(project, Helping::Stuck { why, detail });
			}
			Heard::Stuck { why, detail } => {
				self.end_in_harness(project, Helping::Stuck { why, detail });
			}
			// What a bot shows in its own conversation has no place in this one.
			_ => {}
		}
	}

	pub(super) fn end_in_harness(&mut self, project: ProjectId, now: Helping) {
		if let Some(harness) = self.bots.in_harness.get_mut(&project) {
			harness.turn = None;
			harness.writing = false;
		}
		self.tell_helping(project, now);
		self.start_queued();
	}

	/// What was said there before Astreo was closed and has no answer, for the person to try again.
	pub(super) fn take_up_in_harness(&mut self, project: ProjectId, asked: Written, why: Snag) {
		if self.data.world.project(project).is_some() {
			self.bots.in_harness.entry(project).or_default().asked = asked;
			let detail = String::new();
			self.tell_helping(project, Helping::Stuck { why, detail });
		}
	}

	pub(crate) fn stop_of_harness(&mut self, project: ProjectId) {
		let Some(harness) = self.bots.in_harness.get_mut(&project) else {
			return;
		};
		harness.later.clear();
		if harness.turn.is_some() {
			if let Some(mind) = self.bots.mind() {
				mind.stop_in_harness(project);
			}
			self.end_in_harness(project, Helping::Idle);
		}
	}

	/// Answers again what it could not answer.
	pub(crate) fn retry_of_harness(&mut self, project: ProjectId) {
		if let Some(harness) = self.bots.in_harness.get_mut(&project)
			&& matches!(harness.now, Helping::Stuck { .. })
		{
			let asked = harness.asked.clone();
			harness.later.push_front(asked);
			self.start_queued();
		}
	}

	pub(super) fn retry_failed_harnesses(&mut self, is_over: impl Fn(&Snag) -> bool) {
		let waits = |now: &Helping| matches!(now, Helping::Stuck { why, .. } if is_over(why));
		let projects: Vec<ProjectId> = (self.bots.in_harness.iter())
			.filter(|(_, harness)| waits(&harness.now))
			.map(|(project, _)| *project)
			.collect();
		for project in projects {
			self.retry_of_harness(project);
		}
	}
}
