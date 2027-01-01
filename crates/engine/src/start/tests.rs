use std::{fs, path::Path};

use async_channel::Receiver;

use super::*;
use crate::{Command, Conversation, Engine, World, project::testing::Folder};

struct Open {
	engine: Engine,
	updates: Receiver<Update>,
}

impl Open {
	fn new(data: &Folder) -> Self {
		let (engine, updates) = Engine::open(&data.path().join("astreo.db")).unwrap();
		Self { engine, updates }
	}

	fn until<T>(&self, mut wanted: impl FnMut(Update) -> Option<T>) -> T {
		loop {
			let update = self.updates.recv_blocking().expect("the engine is there");
			if let Update::Failed(failure) = &update {
				panic!("{failure:?}");
			}
			if let Some(found) = wanted(update) {
				return found;
			}
		}
	}

	fn add(&self, path: &Path) -> ProjectId {
		self.engine.send(Command::AddProject { path: path.into() });
		self.until(|update| match update {
			Update::Added(project) => Some(project),
			_ => None,
		})
	}

	fn start(&self, project: ProjectId, text: &str) -> TaskId {
		self.engine.send(Command::NewTask {
			project,
			text: text.into(),
			agent: Agent::Claude,
			model: Some("opus".into()),
			base: Start::DefaultBranch,
		});
		self.until(|update| match update {
			Update::Started(task) => Some(task),
			_ => None,
		})
	}

	fn world(&self, ready: impl Fn(&World) -> bool) -> Arc<World> {
		self.until(|update| match update {
			Update::World(world) if ready(&world) => Some(world),
			_ => None,
		})
	}

	fn conversation(&self, ready: impl Fn(&Conversation) -> bool) -> Arc<Conversation> {
		self.until(|update| match update {
			Update::Conversation(_, conversation) if ready(&conversation) => Some(conversation),
			_ => None,
		})
	}

	fn close(self) {
		drop(self.engine);
		while self.updates.recv_blocking().is_ok() {}
	}
}

fn branch(world: &World) -> Option<&str> {
	world.tasks().next()?.branch.as_deref()
}

#[test]
fn a_task_gets_a_copy_of_the_project_and_the_first_message() {
	let (data, project) = (Folder::new(), Folder::repository());
	project.write("a", "1");
	project.commit("first");
	project.write("a", "not ready");
	let open = Open::new(&data);
	let id = open.add(project.path());
	let first = open.start(id, "First thing");
	let task = open.start(id, "# Export to PDF\nwith photos");
	let world = open.world(|world| world.tasks().all(|task| task.branch.is_some()));
	let tasks = &world.project(id).unwrap().tasks;
	assert_eq!([tasks[0].id, tasks[1].id], [task, first]);
	assert_eq!(tasks[0].title, "Export to PDF");
	assert_eq!(tasks[0].state, TaskState::Paused);
	let copies = data.path().join("copies");
	let copy = fs::read_dir(copies).unwrap().next().unwrap().unwrap();
	let copied = fs::read_to_string(copy.path().join("export-to-pdf/a")).unwrap();
	assert_eq!(copied, "1", "what has no commit stays where it is");
	open.close();

	let open = Open::new(&data);
	assert_eq!(branch(&open.world(|_| true)), Some("export-to-pdf"));
	open.engine.send(Command::OpenTask(task));
	let said = open.conversation(|_| true);
	let text = "# Export to PDF\nwith photos".into();
	assert_eq!(said.entries, [Arc::new(Entry::Person { text })]);
	open.close();
}

#[test]
fn what_keeps_a_task_from_starting_is_said_until_it_starts() {
	let (data, project) = (Folder::new(), Folder::new());
	let open = Open::new(&data);
	let id = open.add(project.path());
	let task = open.start(id, "Do it");
	let failed = Arc::new(Entry::NotStarted(StartFailure::NotARepository));
	open.conversation(|said| said.entries.get(1) == Some(&failed));
	project.git(&["init", "-q", "-b", "main"]);
	open.engine.send(Command::StartTask(task));
	let failed = Arc::new(Entry::NotStarted(StartFailure::NoCommits));
	let said = open.conversation(|said| said.entries.get(1) == Some(&failed));
	assert_eq!(said.entries.len(), 2);
	open.close();

	// It waits for the person, also after closing.
	let open = Open::new(&data);
	project.write("a", "1");
	project.commit("first");
	open.engine.send(Command::StartTask(task));
	open.conversation(|said| said.entries.len() == 1);
	open.world(|world| branch(world) == Some("do-it"));
	open.close();
}

#[test]
fn a_task_that_was_starting_goes_on_the_next_time() {
	let (data, project) = (Folder::new(), Folder::repository());
	project.write("a", "1");
	project.commit("first");
	let open = Open::new(&data);
	let id = open.add(project.path());
	open.start(id, "Do it");
	open.world(|world| branch(world).is_some());
	open.close();
	// As if it had closed before the copy was ready.
	let db = rusqlite::Connection::open(data.path().join("astreo.db")).unwrap();
	db.execute_batch("UPDATE starts SET copy = NULL; UPDATE tasks SET branch = NULL")
		.unwrap();
	drop(db);
	let open = Open::new(&data);
	open.world(|world| branch(world) == Some("do-it-2"));
	open.close();
}

#[test]
fn a_project_says_the_branches_it_can_start_from() {
	let (data, project) = (Folder::new(), Folder::repository());
	project.write("a", "1");
	project.commit("first");
	let open = Open::new(&data);
	let id = open.add(project.path());
	let bases = || {
		open.engine.send(Command::LookAtBases(id));
		open.until(|update| match update {
			Update::Bases(_, bases) => Some(bases.unwrap()),
			_ => None,
		})
	};
	assert_eq!(
		(bases().default.as_deref(), bases().checked_out),
		(Some("main"), None)
	);
	project.git(&["switch", "-q", "-c", "mine"]);
	assert_eq!(bases().checked_out.as_deref(), Some("mine"));
	project.git(&["switch", "-q", "--detach"]);
	assert_eq!(bases().checked_out, None);
	open.close();
}

#[test]
fn what_was_being_written_is_there_the_next_time() {
	let (data, one, two) = (Folder::new(), Folder::new(), Folder::new());
	let open = Open::new(&data);
	let (one, two) = (open.add(one.path()), open.add(two.path()));
	for (project, text) in [
		(one, "half a"),
		(two, "gone"),
		(one, "half a thought"),
		(two, ""),
	] {
		let text = text.into();
		open.engine.send(Command::SetDraft { project, text });
	}
	open.close();

	let drafts = |open: &Open| {
		open.until(|update| match update {
			Update::Drafts(drafts) => Some(drafts),
			_ => None,
		})
	};
	let open = Open::new(&data);
	assert_eq!(drafts(&open), [(one, "half a thought".to_owned())]);
	open.start(one, "half a thought");
	open.close();
	let open = Open::new(&data);
	assert_eq!(drafts(&open), []);
	open.close();
}

#[test]
fn a_folder_that_was_moved_is_found_again() {
	let (data, place) = (Folder::new(), Folder::new());
	for name in ["app", "other"] {
		fs::create_dir(place.path().join(name)).unwrap();
	}
	let open = Open::new(&data);
	let project = open.add(&place.path().join("app"));
	open.add(&place.path().join("other"));
	let moved = place.path().join("moved");
	fs::rename(place.path().join("app"), &moved).unwrap();
	open.engine.send(Command::CheckFolders);
	open.world(|world| world.projects[0].missing);
	let point = |path: &Path| {
		let path = path.to_path_buf();
		open.engine.send(Command::PointProject { project, path });
	};
	point(&moved);
	let world = open.world(|world| !world.projects[0].missing);
	assert_eq!(world.projects[0].path, moved);
	assert_eq!(world.projects[0].name, "app");
	point(&place.path().join("other"));
	let failure = loop {
		if let Update::Failed(failure) = open.updates.recv_blocking().unwrap() {
			break failure;
		}
	};
	let path = place.path().join("other");
	assert_eq!(
		failure,
		Failure::Project(crate::ProjectFailure::Taken { path })
	);
	open.close();
}

#[test]
fn the_first_line_makes_a_title() {
	for (text, wanted) in [
		("Exporta las recetas a PDF.", "Exporta las recetas a PDF"),
		(
			"\n\n  ## Fix   the `save` button\n\nIt is broken",
			"Fix the save button",
		),
		("- [ ] **Importar** citas", "Importar citas"),
		("¿Por qué falla?", "¿Por qué falla?"),
		("```\npanic at main.rs\n```", "panic at main.rs"),
		("…\n¿y esto?", "¿y esto?"),
		("🙂", "🙂"),
		("> #42 no se abre", "42 no se abre"),
		(
			"El botón de guardar no hace nada. Lo pulso varias veces y la receta sigue sin estar",
			"El botón de guardar no hace nada",
		),
		(
			"Hola! Cuando abro la aplicación en el teléfono la lista de recetas tarda mucho en salir",
			"Hola! Cuando abro la aplicación en el teléfono la lista de…",
		),
		(
			"https://example.com/a/very/long/address/that/has/no/spaces/at/all/and/goes/on",
			"https://example.com/a/very/long/address/that/has/no/spaces/…",
		),
		(
			"レシピをPDFに書き出したいです。写真も一緒に入れてください、そして台所で印刷できるように文字を大きくして、ページ番号も付けてください。",
			"レシピをPDFに書き出したいです",
		),
	] {
		assert_eq!(title(text), wanted);
	}
	// A family is one letter, and never cut in half.
	let families = title(&"👨‍👩‍👧".repeat(80));
	assert_eq!(families, format!("{}…", "👨‍👩‍👧".repeat(59)));
}
