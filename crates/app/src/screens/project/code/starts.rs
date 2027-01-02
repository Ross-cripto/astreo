//! Beginning a task about what is looked at, when there is no open one to ask.

use std::sync::Arc;

use astreo_engine::{Agent, Command, Origin, ProjectId, Start, Written, browse::CodeOf};

use crate::AppState;

pub struct Starts {
	project: ProjectId,
	agent: Agent,
	model: Option<Arc<str>>,
	base: Start,
}

impl Starts {
	/// None without the folder of the project or without an agent that can work in it. `branch` is
	/// the one being looked at.
	pub fn find(state: &AppState, of: CodeOf, branch: Option<String>) -> Option<Self> {
		let project = state.world.projects.iter().find(|project| match of {
			CodeOf::Project(id) => project.id == id,
			CodeOf::Task(id) => project.tasks.iter().any(|task| task.id == id),
		})?;
		if project.missing {
			return None;
		}
		let writes = &state.settings.roles.writes;
		// Until the engine has looked, nobody knows that it is not there.
		let agent = match &state.available {
			None => writes.agent,
			Some(available) => {
				let fits = || {
					let all = available.iter().map(|known| known.agent);
					all.filter(|agent| project.origin.takes(*agent))
				};
				fits()
					.find(|agent| *agent == writes.agent)
					.or_else(|| fits().next())?
			}
		};
		let model = writes.model.as_deref().filter(|_| writes.agent == agent);
		let base = match (project.origin, branch) {
			// The only one that is brought again before each task.
			(Origin::Others, _) => Start::DefaultBranch,
			(Origin::Own, Some(branch)) => Start::Branch(branch),
			(Origin::Own, None) => Start::CheckedOut,
		};
		Some(Self {
			project: project.id,
			agent,
			model: model.map(Arc::from),
			base,
		})
	}

	pub fn command(self, text: Written) -> Command {
		Command::NewTask {
			project: self.project,
			text,
			agent: self.agent,
			model: self.model,
			base: self.base,
		}
	}
}
