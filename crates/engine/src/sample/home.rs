//! The list of projects in the screens where a task starts and a project is added.

use std::{sync::Arc, time::SystemTime};

use super::world;
use crate::{
	Agent, Available, Bot, BotState, Look, Origin, Project, ProjectId, TaskState, World,
	agent::Model,
};

/// The project that is being added in some of them.
pub const ADDED: ProjectId = ProjectId(9);

pub fn available() -> Arc<[Available]> {
	let model = |id: &str, name: &str| Model {
		id: id.into(),
		name: name.into(),
		description: String::new(),
	};
	[
		Available {
			agent: Agent::Claude,
			models: [
				model("opus", "Opus 5.6"),
				model("sonnet", "Sonnet 5.6"),
				model("haiku", "Haiku 5.5"),
			]
			.into(),
		},
		Available {
			agent: Agent::Codex,
			models: [model("gpt-5.5-codex", "GPT-5.5 Codex")].into(),
		},
	]
	.into()
}

/// Nothing yet, but the bot that comes with the app.
pub fn first_day(now: SystemTime) -> World {
	World {
		projects: Vec::new(),
		bots: vec![helper(&world(now), "¿Por dónde empezamos?", now)],
	}
}

/// One project, without tasks.
pub fn empty_project(now: SystemTime) -> World {
	World {
		projects: vec![project("riego", Look::ALL[5], Origin::Own)],
		bots: vec![helper(&world(now), "riego ya está listo", now)],
	}
}

/// The world of the other screens with a project of others, just added.
pub fn others_added(now: SystemTime) -> World {
	let mut world = world(now);
	world.bots[0] = helper(&world, "¿Qué falla?", now);
	let others = world
		.projects
		.iter()
		.position(|project| project.origin == Origin::Others)
		.unwrap_or(0);
	world
		.projects
		.insert(others, project("trazos", Look::ALL[4], Origin::Others));
	world
}

/// The same world when the computer where all this runs does not answer.
pub fn lost(now: SystemTime) -> World {
	let mut world = world(now);
	for bot in &mut world.bots {
		let bot = Arc::make_mut(bot);
		bot.state = BotState::Paused;
	}
	for project in &mut world.projects {
		for task in &mut Arc::make_mut(project).tasks {
			if matches!(task.state, TaskState::Working { .. }) {
				Arc::make_mut(task).state = TaskState::Paused;
			}
		}
	}
	world
}

fn helper(world: &World, last: &str, now: SystemTime) -> Arc<Bot> {
	Arc::new(Bot {
		last: last.into(),
		state: BotState::Calm,
		changed_at: now,
		..(*world.bots[0]).clone()
	})
}

fn project(name: &str, look: Look, origin: Origin) -> Arc<Project> {
	Arc::new(Project {
		id: ADDED,
		name: name.into(),
		path: format!("/home/ana/{name}").into(),
		look,
		origin,
		missing: false,
		git: true,
		tasks: Vec::new(),
	})
}
