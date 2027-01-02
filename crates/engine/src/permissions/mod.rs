//! When an agent has to hand in a plan, and what it does without asking: for all the projects, and for
//! the ones that want something else.
//!
//! Merging is not here because it is always the person's.

mod hosts;
pub(crate) mod library;
mod records;
#[cfg(test)]
mod tests;
pub(crate) mod web;

use std::collections::BTreeMap;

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
	pub(crate) fn strictest() -> Self {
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
}

/// What the person wants otherwise in one project, and nothing else: in the rest it goes on as all.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnPermissions {
	pub plan: BTreeMap<Delicate, bool>,
	pub many_files: Option<bool>,
	pub files: Option<usize>,
	pub opens_pull: Option<bool>,
	pub starts_web: Option<bool>,
	pub searches: Option<bool>,
}

impl OwnPermissions {
	pub fn is_empty(&self) -> bool {
		*self == Self::default()
	}

	/// What holds with this over what holds in all.
	pub fn over(&self, all: &Permissions) -> Permissions {
		let mut both = Permissions {
			plan: all.plan.clone(),
			many_files: self.many_files.unwrap_or(all.many_files),
			files: self.files.unwrap_or(all.files),
			opens_pull: self.opens_pull.unwrap_or(all.opens_pull),
			starts_web: self.starts_web.unwrap_or(all.starts_web),
			searches: self.searches.unwrap_or(all.searches),
		};
		for (delicate, asks) in &self.plan {
			both.ask_for(*delicate, *asks);
		}
		both
	}

	/// Takes what the person changed from `was` to `to`, and no more. What ends as in all is not of the
	/// project any more.
	fn change(&mut self, was: &Permissions, to: &Permissions, all: &Permissions) {
		fn take<T: PartialEq + Copy>(own: &mut Option<T>, was: T, to: T, all: T) {
			if was != to {
				*own = (to != all).then_some(to);
			}
		}
		for delicate in Delicate::ALL {
			let asks = to.asks_for(delicate);
			if was.asks_for(delicate) == asks {
				continue;
			}
			self.plan.remove(&delicate);
			if all.asks_for(delicate) != asks {
				self.plan.insert(delicate, asks);
			}
		}
		take(
			&mut self.many_files,
			was.many_files,
			to.many_files,
			all.many_files,
		);
		take(&mut self.files, was.files, to.files, all.files);
		take(
			&mut self.opens_pull,
			was.opens_pull,
			to.opens_pull,
			all.opens_pull,
		);
		take(
			&mut self.starts_web,
			was.starts_web,
			to.starts_web,
			all.starts_web,
		);
		take(&mut self.searches, was.searches, to.searches, all.searches);
	}
}

impl Harnesses {
	/// What holds in a project: what the person said for `all`, and over it what they said for this one.
	pub fn permissions_in(&self, project: ProjectId, all: &Permissions) -> Permissions {
		match self.permissions.get(&project) {
			Some(Ok(own)) => own.over(all),
			Some(Err(_)) => {
				let strictest = Permissions::strictest();
				Permissions {
					files: strictest.files.min(all.files),
					..strictest
				}
			}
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

	/// Changes what the person wants otherwise in one project. While what there is can't be read nothing
	/// is changed: it would be lost without the person knowing.
	pub(crate) fn change_permissions(
		&mut self,
		project: ProjectId,
		was: &Permissions,
		to: &Permissions,
	) {
		if self.data.world.project(project).is_none() {
			return;
		}
		let mut own = match self.data.harnesses.permissions.get(&project) {
			Some(Ok(own)) => own.clone(),
			Some(Err(error)) => return self.tell(Update::Failed(error.clone().into())),
			None => OwnPermissions::default(),
		};
		own.change(was, to, &self.settings.permissions);
		let own = (!own.is_empty()).then_some(own);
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
		own: Option<&OwnPermissions>,
	) -> Result<(), StoreError> {
		let db = self.store.as_ref().map(|store| store.db());
		db.map_or(Ok(()), |db| records::write(db, project, own))
	}
}
