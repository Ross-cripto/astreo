//! The guardrails of every project, kept in the database and changed only from a conversation.
//!
//! One that can't be read is an error and never an empty list: [`Harnesses::of`] gives no harness to
//! judge with, so nothing can go on as if there were no rules.

mod records;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, env, sync::Arc};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{
	Conversation, Entry, Failure, ProjectId, StoreError, Update,
	engine::State,
	limits::{Area, Guardrail, GuardrailId, Harness, Place, Problem, Proposal, Scope},
};

/// What holds in each project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Harnesses {
	/// What holds in all of them.
	pub everywhere: Result<Harness, StoreError>,
	/// What each project has besides. One with nothing of its own is not here.
	pub own: HashMap<ProjectId, Result<Vec<Guardrail>, StoreError>>,
	/// Changes that are not made until the person says yes in the window.
	pub softer: Vec<Softer>,
	/// The highest number ever given to a guardrail. What an audit says of one that was taken out
	/// must not be read as said of another.
	given: u64,
	asked: u64,
}

/// A change that lets through something that is not let through now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Softer {
	/// For the answer to be about what the person read, and not about what came after.
	pub number: u64,
	pub old: Guardrail,
	/// Nothing when it is taken out.
	pub new: Option<Guardrail>,
}

/// Why a guardrail was not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarnessFailure {
	/// It does not do what it says. The agent that wrote it can correct it.
	Refused(Vec<Problem>),
	/// The guardrail or the project is not there any more.
	Gone,
}

/// What came of asking for a change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
	Made,
	/// It waits for the person, in [`Harnesses::softer`].
	Waits,
}

impl Default for Harnesses {
	fn default() -> Self {
		Self::new(Ok(Harness::default()), HashMap::new())
	}
}

impl Harnesses {
	pub(crate) fn new(
		everywhere: Result<Harness, StoreError>,
		own: HashMap<ProjectId, Result<Vec<Guardrail>, StoreError>>,
	) -> Self {
		Self {
			everywhere,
			own,
			softer: Vec::new(),
			given: 0,
			asked: 0,
		}
	}

	/// What holds in a project: its own guardrails and the ones of all of them.
	pub fn of(&self, project: ProjectId) -> Result<Harness, StoreError> {
		let mut harness = self.everywhere.clone()?;
		if let Some(own) = self.own.get(&project) {
			let mut all = own.clone()?;
			all.append(&mut harness.guardrails);
			harness.guardrails = all;
		}
		Ok(harness)
	}

	fn all(&self) -> impl Iterator<Item = &Guardrail> {
		let everywhere = self.everywhere.iter().flat_map(|all| &all.guardrails);
		everywhere.chain(self.own.values().flatten().flatten())
	}

	fn readable(&self, scope: Scope) -> Result<(), StoreError> {
		match scope {
			Scope::Everywhere => self.everywhere.as_ref().map(|_| ()),
			Scope::Project(project) => self
				.own
				.get(&project)
				.map_or(Ok(()), |own| own.as_ref().map(|_| ())),
		}
		.map_err(Clone::clone)
	}

	/// Puts `new` where the one with its id was, or takes that one out.
	fn change(&mut self, id: &GuardrailId, mut new: Option<Guardrail>) {
		let everywhere = self.everywhere.iter_mut().map(|all| &mut all.guardrails);
		for list in everywhere.chain(self.own.values_mut().flatten()) {
			let Some(at) = list.iter().position(|known| known.id == *id) else {
				continue;
			};
			match new.take_if(|new| new.scope == list[at].scope) {
				Some(new) => list[at] = new,
				None => {
					list.remove(at);
				}
			}
		}
		if let Some(new) = new {
			match new.scope {
				Scope::Everywhere => {
					if let Ok(all) = &mut self.everywhere {
						all.guardrails.push(new);
					}
				}
				Scope::Project(project) => {
					if let Ok(own) = self.own.entry(project).or_insert_with(|| Ok(Vec::new())) {
						own.push(new);
					}
				}
			}
		}
	}
}

impl State {
	pub(crate) fn read_harnesses(&mut self) {
		if let Some(store) = &self.store {
			self.data.harnesses = records::read(store.db());
		}
	}

	/// What holds in a project, ready to judge. With an error nobody knows what holds there, so
	/// nothing may be done in it.
	pub(crate) fn harness(&self, project: ProjectId) -> Result<Harness, StoreError> {
		self.data.harnesses.of(project)
	}

	/// Tries a guardrail and keeps it, in place of `replaces` if there is one. `answer` runs in the
	/// engine's thread with what came of it, which is what the agent that wrote it has to be told.
	pub(crate) fn keep_guardrail(
		&self,
		proposal: Proposal,
		scope: Scope,
		replaces: Option<GuardrailId>,
		answer: impl FnOnce(&mut State, Result<Change, Failure>) + Send + 'static,
	) {
		let copy = match scope {
			Scope::Everywhere => env::temp_dir().join("project"),
			Scope::Project(project) => match self.data.world.project(project) {
				Some(project) => project.path.clone(),
				None => {
					self.back()
						.apply(move |state| answer(state, Err(HarnessFailure::Gone.into())));
					return;
				}
			},
		};
		let place = Place {
			project: match scope {
				Scope::Everywhere => ProjectId(0),
				Scope::Project(project) => project,
			},
			folder: copy.clone(),
			copy,
			home: env::home_dir().unwrap_or_default(),
			writable: Vec::new(),
			branch: Some("task".into()),
			protected: vec!["main".into(), "master".into()],
		};
		self.work(
			"try guardrail",
			// It gets its id when it is kept: another one may be tried at the same time.
			move || proposal.keep(GuardrailId(String::new()), scope, &place),
			move |state, tried| {
				let kept = match tried {
					Ok(guardrail) => state.put_guardrail(guardrail, replaces),
					Err(problems) => Err(HarnessFailure::Refused(problems).into()),
				};
				answer(state, kept);
			},
		);
	}

	fn put_guardrail(
		&mut self,
		mut new: Guardrail,
		replaces: Option<GuardrailId>,
	) -> Result<Change, Failure> {
		let harnesses = &mut self.data.harnesses;
		harnesses.readable(new.scope)?;
		if let Scope::Project(project) = new.scope
			&& self.data.world.project(project).is_none()
		{
			return Err(HarnessFailure::Gone.into());
		}
		let Some(id) = replaces else {
			new.id = GuardrailId(format!("g{}", harnesses.given + 1));
			self.write_guardrail(&new.id.clone(), Some(new))?;
			self.data.harnesses.given += 1;
			self.tell_harnesses();
			return Ok(Change::Made);
		};
		let old = self.guardrail(&id)?;
		new.id = id;
		if old.is_softer(&new) {
			self.ask_softer(old, Some(new));
			return Ok(Change::Waits);
		}
		self.write_guardrail(&new.id.clone(), Some(new))?;
		self.tell_harnesses();
		Ok(Change::Made)
	}

	/// Asks the person to take a guardrail out.
	pub(crate) fn remove_guardrail(&mut self, id: &GuardrailId) -> Result<Change, Failure> {
		let old = self.guardrail(id)?;
		self.ask_softer(old, None);
		Ok(Change::Waits)
	}

	fn guardrail(&self, id: &GuardrailId) -> Result<Guardrail, Failure> {
		let found = self.data.harnesses.all().find(|known| known.id == *id);
		Ok(found.cloned().ok_or(HarnessFailure::Gone)?)
	}

	fn ask_softer(&mut self, old: Guardrail, new: Option<Guardrail>) {
		let harnesses = &mut self.data.harnesses;
		harnesses.softer.retain(|softer| softer.old.id != old.id);
		harnesses.asked += 1;
		harnesses.softer.push(Softer {
			number: harnesses.asked,
			old,
			new,
		});
		self.tell_harnesses();
	}

	/// The person's answer in the window to a change that lets more through.
	pub(crate) fn answer_softer(&mut self, number: u64, yes: bool) {
		let waiting = &self.data.harnesses.softer;
		let Some(at) = waiting.iter().position(|softer| softer.number == number) else {
			return;
		};
		if yes {
			let Softer { old, new, .. } = waiting[at].clone();
			// It goes on waiting, so the person can say it again.
			if let Err(failure) = self.write_guardrail(&old.id, new) {
				self.tell(Update::Failed(failure));
				return;
			}
		} else {
			self.data.harnesses.softer.remove(at);
		}
		self.tell_harnesses();
	}

	/// The person has seen the guardrails of a kind, so they are not new any more.
	pub(crate) fn see_guardrails(&mut self, project: ProjectId, area: Area) {
		let new: Vec<Guardrail> = self
			.data
			.harnesses
			.all()
			.filter(|known| known.new && known.area == area && known.scope.holds_in(project))
			.cloned()
			.collect();
		if new.is_empty() {
			return;
		}
		for mut guardrail in new {
			guardrail.new = false;
			if let Err(error) = self.save_guardrail(&guardrail.id, Some(&guardrail)) {
				self.tell(Update::Failed(error.into()));
				return;
			}
			self.data
				.harnesses
				.change(&guardrail.id.clone(), Some(guardrail));
		}
		self.tell_harnesses();
	}

	/// On the disk first: what could not be saved does not hold, and what held before does.
	fn write_guardrail(&mut self, id: &GuardrailId, new: Option<Guardrail>) -> Result<(), Failure> {
		self.save_guardrail(id, new.as_ref())?;
		self.data.harnesses.change(id, new);
		// What was asked about the one that was there says nothing of this one.
		self.data
			.harnesses
			.softer
			.retain(|softer| softer.old.id != *id);
		Ok(())
	}

	fn save_guardrail(
		&self,
		id: &GuardrailId,
		guardrail: Option<&Guardrail>,
	) -> Result<(), StoreError> {
		let db: Option<&Connection> = self.store.as_ref().map(|store| store.db());
		db.map_or(Ok(()), |db| records::write(db, id, guardrail))
	}

	/// The database forgets them with the project.
	pub(crate) fn forget_harness(&mut self, project: ProjectId) {
		let harnesses = &mut self.data.harnesses;
		let about = |guardrail: &Guardrail| guardrail.scope == Scope::Project(project);
		harnesses
			.softer
			.retain(|softer| !about(&softer.old) && !softer.new.as_ref().is_some_and(about));
		harnesses.own.remove(&project);
		self.data.harness_talks.remove(&project);
		self.tell_harnesses();
	}

	/// Says something in the conversation where the harness of a project is made, if there is one.
	pub(crate) fn say_of_harness(&mut self, project: ProjectId, text: String) {
		if let Some(talk) = self.data.harness_talks.get_mut(&project) {
			let entry = Arc::new(Entry::Person { text: text.into() });
			Arc::make_mut(talk).entries.push(entry);
			let talk: Arc<Conversation> = talk.clone();
			self.tell(Update::HarnessTalk(project, talk));
		}
	}

	pub(crate) fn tell_harnesses(&self) {
		self.change_limits();
		self.tell(Update::Harnesses(Arc::new(self.data.harnesses.clone())));
	}

	pub(crate) fn tell_harness_talks(&self) {
		for (project, talk) in &self.data.harness_talks {
			self.tell(Update::HarnessTalk(*project, talk.clone()));
		}
	}
}
