//! The guardrails of every project, kept in the database and changed only from a conversation.
//!
//! One that can't be read is an error and never an empty list: [`Harnesses::of`] gives no harness to
//! judge with, so nothing can go on as if there were no rules.

mod records;
#[cfg(test)]
mod tests;

use std::{
	collections::{BTreeSet, HashMap},
	env,
	sync::Arc,
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{
	Failure, OwnPermissions, ProjectId, StoreError, Update,
	audit::Looked,
	engine::State,
	limits::{
		Area, Check, Guardrail, GuardrailId, Harness, Name, Place, Problem, Proposal, Reviewer,
		Scope,
	},
};

/// What holds in each project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Harnesses {
	/// What holds in all of them.
	pub everywhere: Result<Harness, StoreError>,
	/// What each project has besides. One with nothing of its own is not here.
	pub own: HashMap<ProjectId, Result<Vec<Guardrail>, StoreError>>,
	/// What its agents have to ask otherwise than [`Settings::permissions`](crate::Settings) says.
	pub permissions: HashMap<ProjectId, Result<OwnPermissions, StoreError>>,
	/// The hosts that the person lets all the tasks of a project get into, by name. One with none is
	/// not here.
	#[serde(default)]
	pub hosts: HashMap<ProjectId, Result<BTreeSet<String>, StoreError>>,
	/// The last one that was taken away, while it can come back.
	#[serde(default)]
	pub closed_host: Option<(ProjectId, String)>,
	/// The agents that look at the tasks of each project. One with none is not here.
	#[serde(default)]
	pub(crate) reviewers: HashMap<ProjectId, Vec<Reviewer>>,
	/// Changes that are not made until the person says yes in the window.
	pub softer: Vec<Softer>,
	/// What is kept and can't be read, which is why one of the above is an error.
	pub damaged: Vec<Damaged>,
	/// The highest number ever given to a guardrail. What an audit says of one that was taken out
	/// must not be read as said of another.
	given: u64,
	asked: u64,
}

/// A change that only the person can say yes to: it lets through something that is not let through
/// now, or it brings a program that runs in their tasks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Softer {
	/// For the answer to be about what the person read, and not about what came after.
	pub number: u64,
	/// Of which guardrail.
	pub id: GuardrailId,
	/// Nothing when it is a new one.
	pub old: Option<Guardrail>,
	/// Nothing when it is taken out.
	pub new: Option<Guardrail>,
}

impl Softer {
	/// True when it would be felt in that project.
	pub fn is_felt_in(&self, project: ProjectId) -> bool {
		let mut sides = self.old.iter().chain(&self.new);
		sides.any(|side| side.scope.holds_in(project))
	}
}

/// A guardrail that is kept and can't be read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Damaged {
	pub id: GuardrailId,
	pub scope: Scope,
	/// What it was called, when at least that can be read.
	pub name: Option<Name>,
}

impl Damaged {
	/// True when it is what keeps the harness of that place from being read.
	pub fn is_felt_in(&self, scope: Scope) -> bool {
		match scope {
			Scope::Everywhere => self.scope == Scope::Everywhere,
			Scope::Project(project) => self.scope.holds_in(project),
		}
	}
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
			permissions: HashMap::new(),
			hosts: HashMap::new(),
			closed_host: None,
			reviewers: HashMap::new(),
			softer: Vec::new(),
			damaged: Vec::new(),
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
		if let Some(reviewers) = self.reviewers.get(&project) {
			harness.reviewers.clone_from(reviewers);
		}
		Ok(harness)
	}

	fn all(&self) -> impl Iterator<Item = &Guardrail> {
		let everywhere = self.everywhere.iter().flat_map(|all| &all.guardrails);
		everywhere.chain(self.own.values().flatten().flatten())
	}

	/// True also when nobody can know it.
	pub(crate) fn has(&self, id: &GuardrailId) -> bool {
		let unread = self.everywhere.is_err() || self.own.values().any(Result::is_err);
		unread || self.all().any(|known| known.id == *id)
	}

	/// True when its guardrail looks with another program now.
	pub(crate) fn is_outdated(&self, looked: &Looked) -> bool {
		let Some(before) = &looked.program else {
			return false;
		};
		let now = self.all().find(|known| known.id == looked.guardrail);
		now.is_some_and(|now| match &now.check {
			Check::Script(script) => script.print() != *before,
			_ => true,
		})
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
		let harness = self.data.harnesses.of(project)?;
		Ok(Harness {
			plan: self.permissions(project).plan_rule(),
			..harness
		})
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
		mut replaces: Option<GuardrailId>,
	) -> Result<Change, Failure> {
		let harnesses = &mut self.data.harnesses;
		harnesses.readable(new.scope)?;
		if let Scope::Project(project) = new.scope
			&& self.data.world.project(project).is_none()
		{
			return Err(HarnessFailure::Gone.into());
		}
		// One that waits for its first yes is corrected where it waits, and not asked about twice.
		let waiting = replaces.take_if(|id| self.is_new(id));
		let old = replaces.map(|id| self.guardrail(&id)).transpose()?;
		new.id = match (waiting, &old) {
			(Some(id), _) => id,
			(None, Some(old)) => old.id.clone(),
			(None, None) => {
				let harnesses = &mut self.data.harnesses;
				harnesses.given += 1;
				GuardrailId(format!("g{}", harnesses.given))
			}
		};
		// A program runs in the person's tasks, so they read it first, whoever wrote it.
		if matches!(new.check, Check::Script(_))
			|| old.as_ref().is_some_and(|old| old.is_softer(&new))
		{
			self.ask_softer(new.id.clone(), old, Some(new));
			return Ok(Change::Waits);
		}
		self.write_guardrail(&new.id.clone(), Some(new))?;
		self.tell_harnesses();
		Ok(Change::Made)
	}

	/// True for one that the person has not said yes to, and that did not hold before either.
	fn is_new(&self, id: &GuardrailId) -> bool {
		let mut softer = self.data.harnesses.softer.iter();
		softer.any(|softer| softer.id == *id && softer.old.is_none())
	}

	/// Asks the person to take a guardrail out. One that never held only stops waiting.
	pub(crate) fn remove_guardrail(&mut self, id: &GuardrailId) -> Result<Change, Failure> {
		if self.is_new(id) {
			self.data.harnesses.softer.retain(|softer| softer.id != *id);
			self.tell_harnesses();
			return Ok(Change::Made);
		}
		let old = self.guardrail(id)?;
		self.ask_softer(id.clone(), Some(old), None);
		Ok(Change::Waits)
	}

	fn guardrail(&self, id: &GuardrailId) -> Result<Guardrail, Failure> {
		let found = self.data.harnesses.all().find(|known| known.id == *id);
		Ok(found.cloned().ok_or(HarnessFailure::Gone)?)
	}

	fn ask_softer(&mut self, id: GuardrailId, old: Option<Guardrail>, new: Option<Guardrail>) {
		let harnesses = &mut self.data.harnesses;
		harnesses.softer.retain(|softer| softer.id != id);
		harnesses.asked += 1;
		harnesses.softer.push(Softer {
			number: harnesses.asked,
			id,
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
			let Softer { id, new, .. } = waiting[at].clone();
			// It goes on waiting, so the person can say it again.
			if let Err(failure) = self.write_guardrail(&id, new) {
				self.tell(Update::Failed(failure));
				return;
			}
		} else {
			self.data.harnesses.softer.remove(at);
		}
		self.tell_harnesses();
	}

	/// Takes out what can't be read of what holds in a place. The person asked for it: until
	/// then nothing can be done there, and after it those guardrails do not hold.
	pub(crate) fn repair_harness(&mut self, scope: Scope) {
		let Some(store) = &self.store else {
			return;
		};
		let damaged = self.data.harnesses.damaged.iter();
		let mut done = damaged
			.filter(|damaged| damaged.is_felt_in(scope))
			.try_for_each(|damaged| records::forget(store.db(), &damaged.id));
		if let Scope::Project(project) = scope
			&& done.is_ok()
			&& matches!(self.data.harnesses.permissions.get(&project), Some(Err(_)))
		{
			done = self.save_permissions(project, None);
		}
		if let Scope::Project(project) = scope
			&& done.is_ok()
		{
			done = self.forget_unread_hosts(project);
		}
		if let Err(error) = done {
			return self.tell(Update::Failed(error.into()));
		}
		let before = std::mem::take(&mut self.data.harnesses);
		self.read_harnesses();
		self.read_permissions();
		self.read_hosts();
		let harnesses = &mut self.data.harnesses;
		harnesses.closed_host = before.closed_host;
		harnesses.softer = before.softer;
		harnesses.reviewers = before.reviewers;
		harnesses.given = harnesses.given.max(before.given);
		harnesses.asked = before.asked;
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

	/// Keeps what the program of a guardrail said the last time.
	pub(crate) fn set_now(&mut self, id: &GuardrailId, now: String) -> Result<(), StoreError> {
		let found = self.data.harnesses.all().find(|known| known.id == *id);
		let Some(mut guardrail) = found.cloned() else {
			return Ok(());
		};
		if guardrail.now.as_ref() != Some(&now) {
			guardrail.now = Some(now);
			self.save_guardrail(id, Some(&guardrail))?;
			self.data.harnesses.change(id, Some(guardrail));
			self.tell_harnesses();
		}
		Ok(())
	}

	/// On the disk first: what could not be saved does not hold, and what held before does.
	fn write_guardrail(&mut self, id: &GuardrailId, new: Option<Guardrail>) -> Result<(), Failure> {
		self.save_guardrail(id, new.as_ref())?;
		self.data.harnesses.change(id, new);
		// What was asked about the one that was there says nothing of this one.
		self.data.harnesses.softer.retain(|softer| softer.id != *id);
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
			.retain(|softer| !softer.old.iter().chain(&softer.new).any(about));
		harnesses.own.remove(&project);
		harnesses.permissions.remove(&project);
		harnesses.hosts.remove(&project);
		harnesses.closed_host.take_if(|(of, _)| *of == project);
		self.forget_harness_talk(project);
		self.tell_harnesses();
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
