//! Gives a task to Claude without a window, and prints what comes of it until it stops:
//! `cargo run -p astreo-engine --example work -- <folder for Astreo> <project> <what to do>`

use std::path::{Path, PathBuf};

use astreo_engine::{Agent, Command, Engine, TaskState, Update};

fn main() {
	let mut arguments = std::env::args().skip(1);
	let mut next = || {
		arguments
			.next()
			.expect("<folder for Astreo> <project> <what to do>")
	};
	let (data, project, text) = (next(), PathBuf::from(next()), next());
	let path = project.canonicalize().expect("the project is there");
	let (engine, updates) =
		Engine::open(&Path::new(&data).join("astreo.db")).expect("the database opens");
	engine.send(Command::AddProject { path: path.clone() });
	let (mut is_asked, mut task, mut has_worked) = (false, None, false);
	while let Ok(update) = updates.recv_blocking() {
		match update {
			Update::World(world) => {
				let Some(project) = world.projects.iter().find(|known| known.path == path) else {
					continue;
				};
				if !is_asked {
					is_asked = true;
					let title = format!("{} {}", project.tasks.len() + 1, text);
					engine.send(Command::NewTask {
						project: project.id,
						title: title.chars().take(40).collect(),
						agent: Agent::Claude,
					});
					continue;
				}
				let Some(known) = project.tasks.iter().max_by_key(|task| task.id.0) else {
					continue;
				};
				println!("{:?}", known.state);
				let is_working = matches!(known.state, TaskState::Working { .. });
				if task.is_none() {
					task = Some(known.id);
					engine.send(Command::Say {
						task: known.id,
						text: text.clone(),
					});
				} else if has_worked && !is_working {
					break;
				}
				has_worked |= is_working;
			}
			Update::Conversation(_, conversation) => {
				println!("{:?}", conversation.entries.last());
			}
			Update::Desk(_, desk) => println!("{:?} {:?}", desk.now, desk.halt),
			Update::Changes(_, changes) => {
				for file in &changes.files {
					println!("{} +{} -{}", file.path, file.added, file.removed);
				}
			}
			Update::Settings(_) => {}
			Update::Failed(failure) => println!("{failure:?}"),
		}
	}
	// Whatever is running ends before the program does.
	drop(engine);
	while updates.recv_blocking().is_ok() {}
}
