use std::{fs, path::PathBuf, sync::Arc};

use async_channel::Receiver;

use super::*;
use crate::{
	Agent, BoardCommand, Changes, Command, Conversation, Engine, Entry, Failure, FileChange,
	TaskId, Update, engine::Message, project::testing::Folder,
};

struct Open {
	data: Folder,
	project: Folder,
	engine: Engine,
	updates: Receiver<Update>,
}

impl Open {
	/// An engine with one project, which has one task.
	fn new() -> Self {
		let (data, project) = (Folder::new(), Folder::repository());
		let (engine, updates) = Engine::open(&data.path().join("astreo.db")).unwrap();
		let open = Self {
			data,
			project,
			engine,
			updates,
		};
		open.engine.send(Command::AddProject {
			path: open.project.path().into(),
		});
		let id = open.world(|world| !world.projects.is_empty()).projects[0].id;
		for title in ["one", "two"] {
			let make = move |state: &mut State| state.make_task(id, title.into(), Agent::Claude);
			let make = Message::Apply(Box::new(make));
			open.engine.inbox.try_send(make).ok().unwrap();
		}
		open.world(|world| world.tasks().count() == 2);
		open
	}

	fn ask(&self, asked: Reach) {
		self.engine.send(Command::Reach(asked));
	}

	fn until<T>(&self, mut wanted: impl FnMut(Update) -> Option<T>) -> T {
		loop {
			let update = self.updates.recv_blocking().expect("the engine is there");
			if let Some(found) = wanted(update) {
				return found;
			}
		}
	}

	fn world(&self, ready: impl Fn(&crate::World) -> bool) -> Arc<crate::World> {
		self.until(|update| match update {
			Update::World(world) if ready(&world) => Some(world),
			_ => None,
		})
	}

	fn reached<T>(&self, mut wanted: impl FnMut(Reached) -> Option<T>) -> T {
		self.until(|update| match update {
			Update::Reached(reached) => wanted(reached),
			_ => None,
		})
	}

	/// Runs something in the engine's thread and brings back what it gives.
	fn run<T: Send + 'static>(&self, run: impl FnOnce(&mut State) -> T + Send + 'static) -> T {
		let (sender, receiver) = async_channel::bounded(1);
		let message = Message::Apply(Box::new(move |state| {
			sender.try_send(run(state)).ok();
		}));
		self.engine.inbox.try_send(message).ok();
		receiver.recv_blocking().unwrap()
	}
}

const ONE: TaskId = TaskId(1);
const TWO: TaskId = TaskId(2);

#[test]
fn a_closed_task_is_found_and_comes_back_even_in_another_session() {
	let open = Open::new();
	open.engine.send(Command::CloseTask(ONE));
	open.engine.send(Command::CloseTask(TWO));
	open.ask(Reach::Everything { first: None });
	let closed = |reached| match reached {
		Reached::Closed(closed) => Some(closed.iter().map(|task| task.id).collect::<Vec<_>>()),
		_ => None,
	};
	assert_eq!(open.reached(closed), [TWO, ONE]);
	let Open {
		data,
		project: _project,
		engine,
		updates,
	} = open;
	drop(engine);
	while updates.recv_blocking().is_ok() {}

	let (engine, updates) = Engine::open(&data.path().join("astreo.db")).unwrap();
	engine.send(Command::Board(BoardCommand::Reopen(ONE)));
	// It is open, so there is nothing to undo that would bring it twice.
	engine.send(Command::UndoClose(ONE));
	engine.send(Command::Reach(Reach::Everything { first: None }));
	let mut open = Vec::new();
	loop {
		match updates.recv_blocking().unwrap() {
			Update::World(world) => open = world.tasks().map(|task| task.id).collect(),
			Update::Reached(reached) => {
				if let Some(closed) = closed(reached) {
					assert_eq!(closed, [TWO]);
					break;
				}
			}
			_ => {}
		}
	}
	assert_eq!(open, [ONE]);
}

#[test]
fn what_was_used_lately_is_remembered() {
	let open = Open::new();
	open.ask(Reach::Used("task:1".into()));
	open.reached(|reached| matches!(reached, Reached::Lately(_)).then_some(()));
	let Open {
		data,
		project: _project,
		engine,
		updates,
	} = open;
	drop(engine);
	while updates.recv_blocking().is_ok() {}
	let (engine, updates) = Engine::open(&data.path().join("astreo.db")).unwrap();
	engine.send(Command::Reach(Reach::Everything { first: None }));
	loop {
		if let Update::Reached(Reached::Lately(lately)) = updates.recv_blocking().unwrap() {
			assert!(lately.contains_key("task:1"));
			break;
		}
	}
}

#[test]
fn a_message_can_bring_the_files_of_the_project_and_what_the_changed_ones_have() {
	let open = Open::new();
	open.project
		.write("src/photo.ts", "\nfunction shrink() {\n}\n");
	open.project.write("src/other.ts", "function other() {}\n");
	open.run(|state| {
		let file = FileChange {
			path: "src/photo.ts".into(),
			added: 3,
			removed: 0,
			read: false,
			rows: Vec::new(),
			fate: crate::Fate::Added,
			unshown: None,
			version: 1,
		};
		let changes = Changes {
			files: vec![Arc::new(file)],
		};
		state.data.changes.insert(ONE, Arc::new(changes));
	});
	open.ask(Reach::FromTask(ONE));
	let files = open.reached(|reached| match reached {
		Reached::Files(_, files) => Some(files),
		_ => None,
	});
	let paths: Vec<&str> = files.iter().map(|file| &*file.path).collect();
	assert_eq!(paths, ["src/other.ts", "src/photo.ts"]);
	let at_hand = open.reached(|reached| match reached {
		Reached::AtHand(ONE, at_hand) => Some(at_hand),
		_ => None,
	});
	let [name] = &at_hand.names[..] else {
		panic!("{:?}", at_hand.names);
	};
	assert_eq!((&*name.name, name.first, name.last), ("shrink", 2, 3));
}

#[test]
fn what_is_dropped_is_kept_next_to_the_database_and_reaches_the_agent() {
	let open = Open::new();
	let other = Folder::new();
	other.write("photo.png", "png");
	open.project.write("a.txt", "what it says");
	// Said this way, no agent starts.
	open.run(|state| {
		let mut conversation = Conversation::default();
		conversation.entries.push(Arc::new(Entry::Person {
			text: "make the button green".into(),
		}));
		state.data.conversations.insert(TWO, Arc::new(conversation));
	});
	open.ask(Reach::Copy {
		beside: Beside::Task(ONE),
		ticket: 7,
		what: Dropped::File(other.path().join("photo.png")),
	});
	let copy = open.reached(|reached| match reached {
		Reached::Copied { ticket: 7, brought } => brought,
		_ => None,
	});
	fs::remove_file(other.path().join("photo.png")).unwrap();

	let text = Written::new([
		Part::Text("Put ".into()),
		Part::Brought(copy),
		Part::Text(" in ".into()),
		Part::Brought(Brought::File {
			path: "a.txt".into(),
		}),
		Part::Text(" like ".into()),
		Part::Brought(Brought::Task {
			id: TWO,
			title: "two".into(),
		}),
	]);
	let source = open.run({
		let text = text.clone();
		move |state| state.source_of(ONE, &text)
	});
	let handed = source.hand(&text);
	assert!(
		handed
			.text
			.starts_with("Put photo.png in `a.txt` like the task \"two\"\n\n<")
	);
	assert!(handed.text.contains("what it says"));
	assert!(handed.text.contains("make the button green"));
	let [picture] = &handed.files[..] else {
		panic!("{:?}", handed.files);
	};
	assert!(picture.starts_with(open.data.path()));
	assert_eq!(fs::read(picture).unwrap(), b"png");

	let gone: PathBuf = other.path().join("gone");
	open.ask(Reach::Copy {
		beside: Beside::Task(ONE),
		ticket: 8,
		what: Dropped::File(gone.clone()),
	});
	let failure = open.until(|update| match update {
		Update::Failed(failure) => Some(failure),
		_ => None,
	});
	assert_eq!(failure, Failure::Copy(CopyFailure::NotFound { path: gone }));
	open.reached(|reached| {
		matches!(
			reached,
			Reached::Copied {
				ticket: 8,
				brought: None
			}
		)
		.then_some(())
	});
}
