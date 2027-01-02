//! When an agent has to hand in a plan, and what it does without asking: for all the projects, and for
//! the ones that want something else.
//!
//! Merging is not here because it is always the person's.

pub(crate) mod library;
mod records;
#[cfg(test)]
mod tests;
pub(crate) mod web;

use serde::{Deserialize, Serialize};

use crate::{
	Harnesses, ProjectId, StoreError, Update,
	engine::State,
	plan::{Delicate, PlanRule},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
	/// What an agent can't touch without an approved plan.
	#[serde(with = "records::each")]
	pub plan: Vec<Delicate>,
	/// Whether it also needs one to change many files.
	pub many_files: bool,
	/// From how many on. It is kept while `many_files` is off.
	pub files: usize,
	/// The pull request is opened when the task is done.
	pub opens_pull: bool,
	pub starts_web: bool,
	/// It looks for things in the web, and reads the pages that the box lets it reach.
	pub searches: bool,
}

impl Default for Permissions {
	fn default() -> Self {
		Self {
			plan: Delicate::ALL.into(),
			many_files: true,
			files: 10,
			opens_pull: false,
			starts_web: true,
			searches: true,
		}
	}
}

impl Permissions {
	/// What holds when nobody knows what the person said.
	fn strictest() -> Self {
		Self {
			opens_pull: false,
			starts_web: false,
			searches: false,
			..Self::default()
		}
	}

	pub fn asks_for(&self, delicate: Delicate) -> bool {
		self.plan.contains(&delicate)
	}

	pub fn ask_for(&mut self, delicate: Delicate, asks: bool) {
		self.plan.retain(|known| *known != delicate);
		if asks {
			self.plan.push(delicate);
			self.plan.sort();
		}
	}

	pub fn plan_rule(&self) -> PlanRule {
		PlanRule {
			files: self.many_files.then_some(self.files.max(1)),
			touches: self.plan.clone(),
		}
	}

	/// What holds when both do: the stricter of the two in each thing.
	pub fn and(&self, other: &Self) -> Self {
		let mut plan = self.plan.clone();
		plan.extend(&other.plan);
		plan.sort();
		plan.dedup();
		Self {
			plan,
			many_files: self.many_files || other.many_files,
			files: match (self.many_files, other.many_files) {
				(true, true) => self.files.min(other.files),
				(false, true) => other.files,
				(_, false) => self.files,
			},
			opens_pull: self.opens_pull && other.opens_pull,
			starts_web: self.starts_web && other.starts_web,
			searches: self.searches && other.searches,
		}
	}
}

impl Harnesses {
	/// What holds in a project: what the person said for `all`, and for this one.
	pub fn permissions_in(&self, project: ProjectId, all: &Permissions) -> Permissions {
		match self.permissions.get(&project) {
			Some(Ok(own)) => all.and(own),
			Some(Err(_)) => all.and(&Permissions::strictest()),
			None => all.clone(),
		}
	}
}

impl State {
	pub(crate) fn read_permissions(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		match records::read(store.db()) {
			Ok(own) => self.data.harnesses.permissions = own,
			Err(error) => {
				// Nobody knows what the person said of any of them.
				let projects = &self.data.world.projects;
				let unknown = projects
					.iter()
					.map(|project| (project.id, Err(error.clone())));
				self.data.harnesses.permissions = unknown.collect();
				self.tell(Update::Failed(error.into()));
			}
		}
	}

	pub(crate) fn permissions(&self, project: ProjectId) -> Permissions {
		let harnesses = &self.data.harnesses;
		harnesses.permissions_in(project, &self.settings.permissions)
	}

	/// What the person wants in one project, besides what holds in all. Nothing leaves only that.
	pub(crate) fn set_permissions(&mut self, project: ProjectId, own: Option<Permissions>) {
		if self.data.world.project(project).is_none() {
			return;
		}
		if let Err(error) = self.save_permissions(project, own.as_ref()) {
			return self.tell(Update::Failed(error.into()));
		}
		let permissions = &mut self.data.harnesses.permissions;
		match own {
			Some(own) => permissions.insert(project, Ok(own)),
			None => permissions.remove(&project),
		};
		self.tell_harnesses();
	}

	pub(crate) fn save_permissions(
		&self,
		project: ProjectId,
		own: Option<&Permissions>,
	) -> Result<(), StoreError> {
		let db = self.store.as_ref().map(|store| store.db());
		db.map_or(Ok(()), |db| records::write(db, project, own))
	}
}
