use std::{
	fs,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicUsize, Ordering},
	},
	time::SystemTime,
};

use async_channel::Receiver;
use rusqlite::Connection;

use super::{schema, *};
use crate::{
	Agent, Bot, BotId, BotShape, BotState, Command, Context, Engine, Entry, Failure, Fate,
	FileChange, Look, Project, ProjectId, Question, QuestionId, TaskState, Update, Welcome,
	engine::{Message, State},
	usage::Spender,
};

/// A folder that goes away with the test.
pub(super) struct Temp(PathBuf);

impl Temp {
	pub(super) fn new() -> Self {
		static NEXT: AtomicUsize = AtomicUsize::new(0);
		let name = format!(
			"astreo-store-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, Ordering::Relaxed)
		);
		let path = std::env::temp_dir().join(name);
		fs::remove_dir_all(&path).ok();
		fs::create_dir_all(&path).unwrap();
		Self(fs::canonicalize(path).unwrap())
	}

	pub(super) fn folder(&self, name: &str) -> PathBuf {
		let path = self.0.join(name);
		fs::create_dir_all(&path).unwrap();
		path
	}

	pub(super) fn database(&self) -> PathBuf {
		self.0.join("data/astreo.db")
	}
}

impl Drop for Temp {
	fn drop(&mut self) {
		fs::remove_dir_all(&self.0).ok();
	}
}

pub(super) struct Open {
	engine: Engine,
	updates: Receiver<Update>,
}

impl Open {
	pub(super) fn new(database: &Path) -> Self {
		let (engine, updates) = Engine::open(database).unwrap();
		Self { engine, updates }
	}

	pub(super) fn send(&self, command: Command) {
		self.engine.send(command);
	}

	pub(super) fn run(&self, change: impl FnOnce(&mut State) + Send + 'static) {
		self.engine
			.inbox
			.try_send(Message::Apply(Box::new(change)))
			.unwrap();
	}

	pub(super) fn until<T>(&self, mut wanted: impl FnMut(Update) -> Option<T>) -> T {
		loop {
			let update = self.updates.recv_blocking().expect("the engine is there");
			if let Some(found) = wanted(update) {
				return found;
			}
		}
	}

	pub(super) fn world(&self, ready: impl Fn(&World) -> bool) -> Arc<World> {
		self.until(|update| match update {
			Update::World(world) if ready(&world) => Some(world),
			Update::Failed(failure) => panic!("{failure:?}"),
			_ => None,
		})
	}

	fn failure(&self) -> Failure {
		self.until(|update| match update {
			Update::Failed(failure) => Some(failure),
			_ => None,
		})
	}

	fn conversation(&self, task: TaskId) -> Arc<Conversation> {
		self.send(Command::OpenTask(task));
		self.until(|update| match update {
			Update::Conversation(of, conversation) if of == task => Some(conversation),
			_ => None,
		})
	}

	pub(super) fn add(&self, path: &Path) -> Arc<World> {
		self.send(Command::AddProject { path: path.into() });
		self.world(|world| world.projects.iter().any(|project| project.path == path))
	}

	pub(super) fn make_task(&self, project: ProjectId, title: &str, agent: Agent) {
		let title = title.to_owned();
		self.run(move |state| state.make_task(project, title, agent));
	}

	/// Waits until everything is on the disk and the database is free.
	pub(super) fn close(self) {
		drop(self.engine);
		while self.updates.recv_blocking().is_ok() {}
	}
}

fn names(world: &World) -> Vec<&str> {
	world.projects.iter().map(|p| p.name.as_str()).collect()
}

fn titles(project: &Project) -> Vec<&str> {
	project.tasks.iter().map(|t| t.title.as_str()).collect()
}

fn count(database: &Path, sql: &str) -> i64 {
	Connection::open(database)
		.unwrap()
		.query_row(sql, [], |row| row.get(0))
		.unwrap()
}

#[test]
fn everything_is_the_same_the_next_time() {
	let temp = Temp::new();
	let first = temp.folder("one/app");
	let second = temp.folder("two/app");
	fs::create_dir(second.join(".git")).unwrap();

	let open = Open::new(&temp.database());
	open.add(&first);
	let world = open.add(&second);
	assert_eq!(names(&world), ["app", "app"]);
	assert_eq!(world.projects[0].look, Look::ALL[0]);
	assert_eq!(world.projects[1].look, Look::ALL[1]);
	assert_eq!(
		(world.projects[0].git, world.projects[1].git),
		(false, true)
	);

	let project = world.projects[0].id;
	for title in ["first", "second", "third"] {
		open.make_task(project, title, Agent::Codex);
	}
	let world = open.world(|world| world.tasks().count() == 3);
	let task = world.projects[0].tasks[1].id;
	assert_eq!(world.projects[0].tasks[1].state, TaskState::Paused);
	open.send(Command::Say {
		task,
		text: "hello".into(),
	});
	open.run(move |state| {
		let conversation = Arc::make_mut(state.data.conversations.get_mut(&task).unwrap());
		conversation
			.entries
			.push(Arc::new(Entry::Question(Question {
				id: QuestionId(1),
				text: "which?".into(),
				options: vec!["a".into()],
				details: Vec::new(),
				about: None,
				answer: None,
			})));
		conversation.model = "a model".into();
		conversation.context = Context { used: 1, total: 9 };
		state.data.world.bots.push(Arc::new(Bot {
			id: BotId(1),
			name: "bot".into(),
			purpose: "tidy".into(),
			shape: BotShape::Egg,
			color: 0x123456,
			state: BotState::News,
			last: "done".into(),
			changed_at: SystemTime::UNIX_EPOCH,
			pinned: false,
		}));
		state.tell_world();
	});
	open.send(Command::Answer {
		task,
		question: QuestionId(1),
		text: "a".into(),
	});
	open.send(Command::PinBot {
		bot: BotId(1),
		pinned: true,
	});
	open.send(Command::RenameProject {
		project,
		name: "  mine ".into(),
	});
	open.send(Command::MoveProject { project, to: 9 });
	open.send(Command::SetSettings(Settings {
		appearance: Appearance::Light,
		language: Language::Es,
		welcome: Welcome::Tour,
		..Settings::default()
	}));
	open.send(Command::CloseTask(world.projects[0].tasks[0].id));
	// The answer starts the agent, which can't make a copy of something that isn't a repository.
	let is_working = |task: &Arc<crate::Task>| matches!(task.state, TaskState::Working { .. });
	let before = open.world(|world| world.tasks().count() == 2 && !world.tasks().any(is_working));
	let said = open.conversation(task);
	assert_eq!(said.entries.len(), 2);
	assert_eq!(said.open_question(), None);
	open.close();

	let open = Open::new(&temp.database());
	let settings = open.until(|update| match update {
		Update::Settings(settings) => Some(settings),
		_ => None,
	});
	assert_eq!(settings.appearance, Appearance::Light);
	assert_eq!(settings.language, Language::Es);
	assert_eq!(settings.welcome, Welcome::Tour);
	// The second picture has what looking at the folders found.
	let world = open.world(|world| world.projects[0].git);
	assert_eq!(*world, *before);
	assert_eq!(names(&world), ["app", "mine"]);
	assert_eq!(titles(&world.projects[1]), ["second", "third"]);
	assert!(world.bots[0].pinned);
	assert_eq!(open.conversation(task), said);
	open.close();
}

#[test]
fn one_more_message_writes_one_row_after_the_stored_ones() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	let project = open.add(&temp.folder("app")).projects[0].id;
	open.make_task(project, "t", Agent::Claude);
	let task = open.world(|world| world.tasks().count() == 1).projects[0].tasks[0].id;
	let say = |open: &Open, text: &str| {
		open.send(Command::Say {
			task,
			text: text.into(),
		});
	};
	say(&open, "one");
	say(&open, "two");
	open.close();

	let db = Connection::open(temp.database()).unwrap();
	db.execute_batch(
		"CREATE TABLE written (position INTEGER);
		CREATE TRIGGER w AFTER INSERT ON entries BEGIN INSERT INTO written VALUES (new.position); END;",
	)
	.unwrap();
	drop(db);

	// Said without opening the task first.
	let open = Open::new(&temp.database());
	say(&open, "three");
	assert_eq!(open.conversation(task).entries.len(), 3);
	// A part that starts a conversation without loading the stored one.
	open.close();
	let open = Open::new(&temp.database());
	open.run(move |state| {
		let conversation = Arc::make_mut(state.data.conversations.entry(task).or_default());
		conversation.entries.push(Arc::new(Entry::Agent {
			text: "four".into(),
		}));
	});
	assert_eq!(open.conversation(task).entries.len(), 4);
	open.close();
	assert_eq!(count(&temp.database(), "SELECT count(*) FROM written"), 2);
	assert_eq!(
		count(&temp.database(), "SELECT sum(position) FROM written"),
		5
	);
}

#[test]
fn closing_and_undoing_are_kept() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	let project = open.add(&temp.folder("app")).projects[0].id;
	for title in ["a", "b", "c"] {
		open.make_task(project, title, Agent::Claude);
	}
	let world = open.world(|world| world.tasks().count() == 3);
	open.send(Command::CloseTask(world.projects[0].tasks[1].id));
	open.send(Command::UndoClose(world.projects[0].tasks[1].id));
	open.send(Command::CloseTask(world.projects[0].tasks[0].id));
	open.close();

	let open = Open::new(&temp.database());
	let world = open.world(|_| true);
	assert_eq!(titles(&world.projects[0]), ["b", "c"]);
	open.close();
}

#[test]
fn a_removed_project_comes_back_as_it_was_until_astreo_closes() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	open.add(&temp.folder("first"));
	let folder = temp.folder("app");
	let app = open.add(&folder).projects[1].id;
	open.add(&temp.folder("last"));
	open.make_task(app, "t", Agent::Claude);
	let task = open.world(|world| world.tasks().count() == 1).projects[1].tasks[0].id;
	open.send(Command::Say {
		task,
		text: "hi".into(),
	});
	let has_come_back = |world: &World| {
		let place = world.projects.iter().position(|project| project.id == app);
		place == Some(1) && world.removed.is_none() && world.task(task).is_some()
	};
	open.send(Command::RemoveProject(app));
	let world = open.world(|world| world.projects.len() == 2);
	assert_eq!(world.removed.as_ref().unwrap().id, app);
	open.send(Command::UndoRemove(app));
	open.world(has_come_back);

	// Adding its folder again is another way to change one's mind.
	open.send(Command::RemoveProject(app));
	open.world(|world| world.projects.len() == 2);
	open.send(Command::AddProject { path: folder });
	open.world(has_come_back);
	open.close();
	let open = Open::new(&temp.database());
	open.world(has_come_back);
	assert!(count(&temp.database(), "SELECT count(*) FROM entries") > 0);

	open.send(Command::RemoveProject(app));
	open.world(|world| world.projects.len() == 2);
	open.close();
	let open = Open::new(&temp.database());
	open.send(Command::UndoRemove(app));
	let world = open.world(|_| true);
	assert_eq!((world.projects.len(), &world.removed), (2, &None));
	open.close();
	for table in ["tasks", "entries"] {
		let all = format!("SELECT count(*) FROM {table}");
		assert_eq!(count(&temp.database(), &all), 0, "{table}");
	}
}

#[test]
fn a_removed_project_leaves_its_folder_and_its_ids_are_not_given_again() {
	let temp = Temp::new();
	let folder = temp.folder("app");
	fs::write(folder.join("keep"), "mine").unwrap();
	let open = Open::new(&temp.database());
	let project = open.add(&folder).projects[0].id;
	open.make_task(project, "t", Agent::Claude);
	let task = open.world(|world| world.tasks().count() == 1).projects[0].tasks[0].id;
	open.send(Command::Say {
		task,
		text: "hi".into(),
	});
	open.run(move |state| state.spend(Spender::Project(project), Agent::Claude, 7));
	open.send(Command::RemoveProject(project));
	open.run(State::forget_removed);
	// Work still going for the removed task must not stop the rest from being saved.
	open.run(move |state| {
		assert_eq!(state.store.as_ref().unwrap().spending().unwrap(), []);
		state.data.conversations.entry(task).or_default();
	});
	open.world(|world| world.projects.is_empty());
	open.close();
	assert_eq!(count(&temp.database(), "SELECT count(*) FROM entries"), 0);
	assert_eq!(fs::read_to_string(folder.join("keep")).unwrap(), "mine");

	let open = Open::new(&temp.database());
	let world = open.add(&folder);
	assert!(world.projects[0].id > project);
	open.make_task(world.projects[0].id, "u", Agent::Claude);
	let world = open.world(|world| world.tasks().count() == 1);
	assert!(world.projects[0].tasks[0].id > task);
	open.close();
}

#[test]
fn a_folder_is_added_once_and_kept_when_it_is_gone() {
	let temp = Temp::new();
	let folder = temp.folder("app");
	std::os::unix::fs::symlink(&folder, temp.0.join("link")).unwrap();
	let open = Open::new(&temp.database());
	open.add(&folder);
	open.send(Command::AddProject {
		path: temp.0.join("link"),
	});
	let other = open.add(&temp.folder("other"));
	assert_eq!(names(&other), ["app", "other"]);
	open.close();

	fs::remove_dir(&folder).unwrap();
	let open = Open::new(&temp.database());
	let world = open.world(|world| world.projects[0].missing);
	assert_eq!(names(&world), ["app", "other"]);
	assert!(!world.projects[1].missing);
	fs::create_dir(&folder).unwrap();
	open.send(Command::CheckFolders);
	open.world(|world| !world.projects[0].missing);
	open.close();
}

#[test]
fn folders_added_together_keep_their_order() {
	let temp = Temp::new();
	let asked = ["c", "a", "b", "a"];
	let open = Open::new(&temp.database());
	open.send(Command::AddProjects(
		asked.map(|name| temp.folder(name)).into(),
	));
	let world = open.world(|world| world.projects.len() == 3);
	assert_eq!(names(&world), ["c", "a", "b"]);
	open.close();
}

#[test]
fn what_is_not_a_folder_is_not_added() {
	let temp = Temp::new();
	let file = temp.0.join("file");
	fs::write(&file, "").unwrap();
	let open = Open::new(&temp.database());
	for (path, wanted) in [
		(
			file.clone(),
			ProjectFailure::NotAFolder { path: file.clone() },
		),
		(
			temp.0.join("nothing"),
			ProjectFailure::NotFound {
				path: temp.0.join("nothing"),
			},
		),
	] {
		open.send(Command::AddProject { path });
		assert_eq!(open.failure(), Failure::Project(wanted));
	}
	open.close();
}

#[test]
fn a_tick_lasts_while_the_file_stays_as_it_was_read() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	let project = open.add(&temp.folder("app")).projects[0].id;
	open.make_task(project, "t", Agent::Claude);
	let task = open.world(|world| world.tasks().count() == 1).projects[0].tasks[0].id;

	// As the part that reads the repository would put them: without ticks.
	let arrive = move |open: &Open, added| {
		open.run(move |state| {
			let file = FileChange {
				path: "src/a".into(),
				added,
				removed: 0,
				read: false,
				rows: Vec::new(),
				fate: Fate::Modified,
				unshown: None,
				version: added as u64,
			};
			let changes = Changes {
				files: vec![Arc::new(file)],
			};
			state.data.changes.insert(task, Arc::new(changes));
			state.tell_changes(task);
		});
	};
	let ticked = |open: &Open, wanted: bool| {
		open.until(|update| match update {
			Update::Changes(_, changes) if changes.files[0].read == wanted => Some(()),
			_ => None,
		});
	};
	arrive(&open, 1);
	open.send(Command::MarkRead {
		task,
		path: "src/a".into(),
		read: true,
	});
	ticked(&open, true);
	open.close();

	let open = Open::new(&temp.database());
	arrive(&open, 1);
	ticked(&open, true);
	arrive(&open, 2);
	ticked(&open, false);
	open.close();
}

#[test]
fn a_second_astreo_does_not_get_the_database() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	assert_eq!(
		Engine::open(&temp.database()).err(),
		Some(StoreError::InUse)
	);
	open.close();
	Open::new(&temp.database()).close();
}

#[test]
fn a_newer_database_is_left_as_it_is() {
	let temp = Temp::new();
	Open::new(&temp.database()).close();
	let db = Connection::open(temp.database()).unwrap();
	db.execute_batch("PRAGMA user_version = 999").unwrap();
	drop(db);
	let before = fs::read(temp.database()).unwrap();
	let known = schema::MIGRATIONS.len() as u32;
	assert_eq!(
		Engine::open(&temp.database()).err(),
		Some(StoreError::Newer { found: 999, known })
	);
	assert_eq!(fs::read(temp.database()).unwrap(), before);
}

#[test]
fn a_file_that_is_not_a_database_is_left_as_it_is() {
	let temp = Temp::new();
	let path = temp.0.join("astreo.db");
	let text = "not a database, but something somebody wrote and wants to keep".repeat(20);
	fs::write(&path, &text).unwrap();
	assert!(matches!(
		Engine::open(&path).err(),
		Some(StoreError::Damaged { .. })
	));
	assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn a_migration_that_stops_halfway_leaves_nothing_behind() {
	let temp = Temp::new();
	let mut db = Connection::open(temp.0.join("m.db")).unwrap();
	let first = "CREATE TABLE a (x); INSERT INTO a VALUES (1);";
	let broken = "CREATE TABLE b (x); DELETE FROM a; INSERT INTO nowhere VALUES (1);";
	assert!(schema::migrate(&mut db, &[first, broken]).is_err());
	assert_eq!(schema::version(&db).unwrap(), 1);
	let holds = |sql| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
	assert_eq!(holds("SELECT count(*) FROM a"), 1);
	assert_eq!(
		holds("SELECT count(*) FROM sqlite_master WHERE name = 'b'"),
		0
	);
	// Mended, it goes on from where it was.
	schema::migrate(&mut db, &[first, "CREATE TABLE b (x);"]).unwrap();
	assert_eq!(schema::version(&db).unwrap(), 2);
}

#[test]
fn a_setting_that_cannot_be_read_leaves_the_others() {
	let temp = Temp::new();
	Open::new(&temp.database()).close();
	let db = Connection::open(temp.database()).unwrap();
	db.execute_batch(
		"INSERT INTO settings VALUES ('appearance', '\"sepia\"'), ('language', '\"en\"'),
		('later', '1')",
	)
	.unwrap();
	let settings = records::settings(&db).unwrap();
	assert_eq!(settings.appearance, Appearance::System);
	assert_eq!(settings.language, Language::En);
}

#[test]
fn a_save_that_fails_is_told_once_and_tried_again() {
	let temp = Temp::new();
	let open = Open::new(&temp.database());
	let project = open.add(&temp.folder("app")).projects[0].id;
	open.run(|state| {
		let db = state.store.as_ref().unwrap().db();
		db.execute_batch("PRAGMA query_only = ON").unwrap();
	});
	let rename = |name: &str| {
		open.send(Command::RenameProject {
			project,
			name: name.into(),
		});
	};
	rename("one");
	assert!(matches!(
		open.failure(),
		Failure::Store(StoreError::Denied { .. })
	));
	rename("two");
	open.run(|state| {
		let db = state.store.as_ref().unwrap().db();
		db.execute_batch("PRAGMA query_only = OFF").unwrap();
	});
	open.world(|world| world.projects[0].name == "two");
	open.close();
	let open = Open::new(&temp.database());
	assert_eq!(names(&open.world(|_| true)), ["two"]);
	open.close();
}

#[test]
fn only_who_never_used_it_gets_the_welcome() {
	let welcome = schema::MIGRATIONS
		.iter()
		.position(|migration| migration.contains("'welcome'"))
		.unwrap();
	for (projects, expected) in [(0, Welcome::Intro), (1, Welcome::Done)] {
		let mut db = Connection::open_in_memory().unwrap();
		schema::migrate(&mut db, &schema::MIGRATIONS[..welcome]).unwrap();
		for id in 0..projects {
			db.execute(
				"INSERT INTO projects (id, position, name, path, look, origin) VALUES (?1, 0, 'app', '/app', '{}', '{}')",
				[id],
			)
			.unwrap();
		}
		schema::migrate(&mut db, schema::MIGRATIONS).unwrap();
		assert_eq!(records::settings(&db).unwrap().welcome, expected);
	}
}
