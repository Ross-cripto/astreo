use std::fs;

use async_channel::Receiver;

use super::*;
use crate::{
	Brought, Command, Engine, Part, ProjectFailure, World, others::tests::apply,
	project::testing::Folder,
};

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

	fn world(&self, ready: impl Fn(&World) -> bool) -> Arc<World> {
		self.until(|update| match update {
			Update::World(world) if ready(&world) => Some(world),
			_ => None,
		})
	}

	fn close(self) {
		drop(self.engine);
		while self.updates.recv_blocking().is_ok() {}
	}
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
	assert_eq!(bases().others, ["mine"]);
	open.close();
}

#[test]
fn what_was_being_written_is_there_the_next_time() {
	let (data, one, two) = (Folder::new(), Folder::new(), Folder::new());
	let open = Open::new(&data);
	let (one, two) = (open.add(one.path()), open.add(two.path()));
	let path = "src/app.rs".into();
	let half = Written::new([
		Part::Text("half a thought of ".into()),
		Part::Brought(Brought::File { path }),
	]);
	for (project, text) in [
		(one, "half a".into()),
		(two, "gone".into()),
		(one, half.clone()),
		(two, Written::default()),
	] {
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
	assert_eq!(drafts(&open), [(one, half.clone())]);
	open.engine.send(Command::NewTask {
		project: one,
		text: half.clone(),
		agent: Agent::Claude,
		model: None,
		base: Start::DefaultBranch,
	});
	let world = open.world(|world| world.tasks().next().is_some());
	let task = world.tasks().next().unwrap();
	assert_eq!(task.title, "half a thought of app.rs");
	let said = open.until(|update| match update {
		Update::Conversation(id, said) if id == task.id => Some(said),
		_ => None,
	});
	assert_eq!(*said.entries[0], Entry::Person { text: half });
	open.close();
	let open = Open::new(&data);
	assert_eq!(drafts(&open), []);
	open.close();
}

#[test]
fn what_was_being_written_in_a_task_is_there_the_next_time() {
	let (data, project) = (Folder::new(), Folder::new());
	let open = Open::new(&data);
	let id = open.add(project.path());
	open.engine.send(Command::NewTask {
		project: id,
		text: "Print the recipes".into(),
		agent: Agent::Claude,
		model: None,
		base: Start::DefaultBranch,
	});
	let world = open.world(|world| world.tasks().next().is_some());
	let task = world.tasks().next().unwrap().id;
	let plan = |text: &str| TaskDraft::Plan {
		part: Some("Cut the sheets".into()),
		text: text.into(),
	};
	let message = |text: &str| TaskDraft::Message(text.into());
	let gone = TaskId(99);
	for (task, draft) in [
		(task, message("And in")),
		(task, plan("By hei")),
		(task, message("And in A5")),
		(task, plan("")),
		(gone, message("To nobody")),
	] {
		open.engine.send(Command::SetTaskDraft(task, draft));
	}
	open.close();

	let drafts = |open: &Open| {
		open.until(|update| match update {
			Update::TaskDrafts(drafts) => Some(drafts),
			_ => None,
		})
	};
	let open = Open::new(&data);
	assert_eq!(drafts(&open), [(task, message("And in A5"))]);
	open.engine.send(Command::RemoveProject(id));
	apply(&open.engine, State::forget_removed);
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
	assert_eq!(failure, Failure::Project(ProjectFailure::Taken { path }));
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
