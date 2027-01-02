//! Who does each part of a task. It is always the same session, with the model and the effort that the
//! person gave to planning, to writing or to reviewing.

use std::{path::Path, sync::Arc};

use super::{Place, Stage, facts::Planner};
use crate::{
	Duty, Effort, TaskId, Written,
	agent::Mode,
	engine::State,
	plan::{Plan, PlanState},
	reach::{Brought, Part, Who},
};

pub(super) struct Doer {
	pub model: Option<Arc<str>>,
	pub effort: Option<Effort>,
}

impl State {
	/// What the agent of a task is about to do when the person says this to it.
	pub(super) fn duty_for(&mut self, task: TaskId, said: &[&Written]) -> Duty {
		if said.iter().any(|said| self.calls_a_reviewer(said)) {
			return Duty::Reviews;
		}
		let plan = self.plan(task).map(|plan| plan.state);
		let plans = self.places.of.get(&task).is_some_and(|place| {
			place.kept.mode == Mode::Plan || place.handed.planner != Planner::Away
		});
		match plan {
			_ if plans => Duty::Plans,
			Some(PlanState::Waiting | PlanState::Later | PlanState::Returned) => Duty::Plans,
			_ => Duty::Writes,
		}
	}

	fn calls_a_reviewer(&mut self, said: &Written) -> bool {
		said.parts().iter().any(|part| {
			let Part::Brought(Brought::Bot {
				who: Who::Agent(id),
				..
			}) = part
			else {
				return false;
			};
			self.know_agents();
			let mut mine = self.data.agents.mine.iter();
			mine.any(|agent| agent.id == *id && agent.manual.only_looks())
		})
	}

	/// The model and the effort for it, where the ones of a task that writes are its own.
	pub(super) fn who(&self, task: TaskId, duty: Duty) -> Doer {
		let agent = self.data.world.task(task).map(|task| task.agent);
		let roles = &self.settings.roles;
		let role = agent.and_then(|agent| roles.of(duty, agent));
		let model = role.and_then(|role| role.model.as_deref().map(Into::into));
		let of_writer = |place: &Place| {
			let models = || place.desk.models.first().map(|model| model.id.clone());
			(place.kept.model.clone()).or_else(|| model.clone().or_else(models))
		};
		let writes = role.is_none_or(|role| std::ptr::eq(role, &raw const roles.writes));
		Doer {
			model: match self.places.of.get(&task) {
				Some(place) if writes => of_writer(place),
				_ => model,
			},
			effort: role.map(|role| role.effort),
		}
	}

	/// What the agent is told from now on is for this. The model that the person gives it in the
	/// meantime holds until it is for something else.
	pub(super) fn serve(&mut self, task: TaskId, duty: Duty) {
		let who = self.who(task, duty);
		let Some(place) = self.places.of.get_mut(&task) else {
			return;
		};
		if let Stage::On(session) = &place.stage
			&& place.duty != duty
		{
			session.serve(duty, who.model, who.effort);
			place.duty = duty;
		}
	}

	/// The one that writes has handed in a plan that needs a yes, and to plan is for another.
	pub(super) fn is_for_planner(&self, task: TaskId, plan: &Plan, before: Option<&Plan>) -> bool {
		let is_new = before.is_none_or(|before| before.version != plan.version);
		let Some(place) = self.places.of.get(&task) else {
			return false;
		};
		let (planner, writer) = (self.who(task, Duty::Plans), self.who(task, Duty::Writes));
		let other = |one: &Option<Arc<str>>| one.is_some() && *one != writer.model;
		is_new
			&& plan.state == PlanState::Waiting
			&& place.duty != Duty::Plans
			&& matches!(place.stage, Stage::On(_))
			&& (other(&planner.model) || planner.effort != writer.effort)
	}

	/// Asks for the plan again to the one that plans, who knows all that was said and read.
	pub(super) fn hand_to_planner(&mut self, task: TaskId, folder: &Path) {
		if let Some(place) = self.places.of.get_mut(&task) {
			place.handed.planner = Planner::Asked;
		}
		self.serve(task, Duty::Plans);
		self.note(
			task,
			format!(
				"This needs a plan, and {} is only a draft. Think it through again, look at whatever you \
				 need, and write the plan there as you were told at the start. Then end your turn without \
				 changing anything else.",
				folder.join(Plan::FILE).display()
			),
		);
	}

	/// The one that plans says that it is small, so nobody has to say yes.
	pub(super) fn go_on_without_a_yes(&mut self, task: TaskId) {
		self.serve(task, Duty::Writes);
		self.note(
			task,
			"The plan needs nobody's approval. Go ahead with it.".into(),
		);
	}

	fn note(&self, task: TaskId, text: String) {
		if let Some(Stage::On(session)) = self.places.of.get(&task).map(|place| &place.stage) {
			session.note(text);
		}
	}
}
