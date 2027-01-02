//! What the agents of the person have done, as it is told: in how many tasks each one looked, where it
//! is now, what it found, and who looks in each project.

use std::{cmp::Reverse, collections::HashMap, sync::Arc};

use super::{Finding, When};
use crate::{Origin, ProjectId, StoreError, Update, engine::State, limits::Reviewer};

impl State {
	/// Something changed in what the agents do, or in who they are.
	pub(crate) fn tell_visits(&mut self) {
		self.know_agents();
		self.tell_agents();
	}

	/// Puts in each agent what it has done. Without a database there is nothing to count.
	pub(crate) fn count_visits(&mut self) {
		if self.store.is_none() {
			return;
		}
		self.know_agents();
		if let Err(error) = self.try_to_count() {
			self.tell(Update::Failed(error.into()));
		}
	}

	fn try_to_count(&mut self) -> Result<(), StoreError> {
		let Some(store) = &self.store else {
			return Ok(());
		};
		let uses = store.tasks_looked_at()?;
		let found = store.findings()?;
		let last = store.last_visits()?;
		let (now, mended) = (self.who_looks(), self.being_mended());
		let world = &self.data.world;
		for agent in &mut self.data.agents.mine {
			let of_now = now.iter().find(|(id, ..)| *id == agent.id);
			let doing = of_now.and_then(|(_, task, since)| {
				let task = world.task(*task)?;
				Some((task.title.clone(), *since))
			});
			let uses = uses.get(&agent.id).copied();
			if (agent.uses, &agent.doing) != (uses, &doing) {
				let agent = Arc::make_mut(agent);
				(agent.uses, agent.doing) = (uses, doing);
			}
		}
		// What is being mended now is not for the person yet.
		let found = found.into_iter().filter(|it| !mended.contains(&it.id));
		self.data.agents.findings = found
			.filter_map(|kept| {
				Some(Finding {
					project: world.project(kept.project)?.look,
					face: kept.face,
					text: kept.text,
					task: kept.task,
					status: kept.status,
					at: kept.at,
				})
			})
			.collect();
		self.weigh_agents()?;
		let world = &self.data.world;
		let mut reviewers: HashMap<ProjectId, Vec<Reviewer>> = HashMap::new();
		for project in &world.projects {
			// To what others wrote they only go when they are called.
			let comes = |when: When| when != When::Called && project.origin != Origin::Others;
			let mine = self.data.agents.mine.iter().filter_map(|agent| {
				let last_ran = last.get(&(project.id, agent.id)).copied();
				let called = agent.says(Vec::new());
				(comes(agent.when()) || last_ran.is_some()).then_some(Reviewer {
					name: called.name,
					included: called.included,
					shape: called.shape,
					color: called.color,
					last_ran,
				})
			});
			let mut mine: Vec<_> = mine.collect();
			mine.sort_by_key(|reviewer| Reverse(reviewer.last_ran));
			if !mine.is_empty() {
				reviewers.insert(project.id, mine);
			}
		}
		if self.data.harnesses.reviewers != reviewers {
			self.data.harnesses.reviewers = reviewers;
			self.tell(Update::Harnesses(Arc::new(self.data.harnesses.clone())));
		}
		Ok(())
	}
}
