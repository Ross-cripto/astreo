use std::{
	fs,
	path::{Path, PathBuf},
	sync::{
		Arc,
		atomic::{AtomicUsize, Ordering},
	},
};

use async_channel::Receiver;

use super::*;
use crate::{
	Command, Engine,
	engine::Message,
	limits::{Act, Attempt, Example, Limit, PathUse, Watch},
};

/// An engine over a database of its own, with one project.
struct Open {
	folder: PathBuf,
	engine: Option<Engine>,
	updates: Receiver<Update>,
	project: ProjectId,
}

impl Open {
	fn new() -> Self {
		static NEXT: AtomicUsize = AtomicUsize::new(0);
		let folder = env::temp_dir().join(format!(
			"astreo-harnesses-{}-{}",
			std::process::id(),
			NEXT.fetch_add(1, Ordering::Relaxed)
		));
		fs::remove_dir_all(&folder).ok();
		fs::create_dir_all(folder.join("app")).unwrap();
		let (engine, updates) = Engine::open(&folder.join("astreo.db")).unwrap();
		let path = folder.join("app");
		engine.send(Command::AddProject { path });
		let mut open = Self {
			folder,
			engine: Some(engine),
			updates,
			project: ProjectId(0),
		};
		open.project = open.until(|update| match update {
			Update::World(world) => world.projects.first().map(|project| project.id),
			_ => None,
		});
		open
	}

	fn send(&self, command: Command) {
		self.engine.as_ref().unwrap().send(command);
	}

	fn until<T>(&self, mut wanted: impl FnMut(Update) -> Option<T>) -> T {
		loop {
			let update = self.updates.recv_blocking().expect("the engine is there");
			if let Some(found) = wanted(update) {
				return found;
			}
		}
	}

	fn told(&self) -> Arc<Harnesses> {
		self.until(|update| match update {
			Update::Harnesses(harnesses) => Some(harnesses),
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

	/// What the part that starts tasks gets.
	fn harness(&self) -> Result<Harness, StoreError> {
		let (send, receive) = async_channel::bounded(1);
		let project = self.project;
		let ask = Message::Apply(Box::new(move |state| {
			send.try_send(state.harness(project)).unwrap();
		}));
		self.engine.as_ref().unwrap().inbox.try_send(ask).unwrap();
		receive.recv_blocking().unwrap()
	}

	/// Closes it, changes the database by hand and opens it again.
	fn again(&mut self, sql: &str) -> Arc<Harnesses> {
		self.engine = None;
		while self.updates.recv_blocking().is_ok() {}
		let path = self.folder.join("astreo.db");
		Connection::open(&path).unwrap().execute_batch(sql).unwrap();
		let (engine, updates) = Engine::open(&path).unwrap();
		(self.engine, self.updates) = (Some(engine), updates);
		self.told()
	}

	fn place(&self) -> Place {
		let copy: PathBuf = self.folder.join("app");
		Place {
			project: self.project,
			folder: copy.clone(),
			copy,
			home: self.folder.join("home"),
			writable: Vec::new(),
			branch: Some("task".into()),
			protected: vec!["main".into()],
		}
	}

	fn act(&self, line: &str) -> Option<Act> {
		let harness = self.harness().unwrap();
		harness
			.judge(&self.place(), &Attempt::Run(line.into()))
			.act()
	}

	fn keep(&self, proposal: Proposal, replaces: Option<&str>) {
		self.send(Command::KeepGuardrail {
			proposal,
			scope: Scope::Project(self.project),
			replaces: replaces.map(|id| GuardrailId(id.into())),
		});
	}
}

impl Drop for Open {
	fn drop(&mut self) {
		self.engine = None;
		while self.updates.recv_blocking().is_ok() {}
		fs::remove_dir_all(Path::new(&self.folder)).ok();
	}
}

fn no_touching(folder: &str, act: Act) -> Proposal {
	Proposal {
		name: format!("Nobody touches {folder}"),
		area: Area::Data,
		limits: vec![Limit {
			watch: Watch::Path {
				does: vec![PathUse::Write, PathUse::Delete],
				like: vec![format!("{folder}/**")],
				except: Vec::new(),
			},
			act,
		}],
		examples: vec![
			Example {
				attempt: Attempt::Write(format!("{folder}/a.json")),
				gives: Some(act),
			},
			Example {
				attempt: Attempt::Read(format!("{folder}/a.json")),
				gives: None,
			},
		],
	}
}

const REMOVE: &str = "rm data/a.json";

#[test]
fn a_guardrail_holds_from_when_it_is_kept_and_the_next_time_too() {
	let mut open = Open::new();
	assert_eq!(open.act(REMOVE), None);
	open.keep(no_touching("data", Act::Stop), None);
	let told = open.told();
	assert!(told.own[&open.project].as_ref().unwrap()[0].new);
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
	// The ones of all projects hold as well.
	assert_eq!(open.act("git push origin main"), Some(Act::Stop));
	assert_eq!(*open.again(""), *told);
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
}

#[test]
fn what_does_not_do_what_it_says_is_not_kept() {
	let mut open = Open::new();
	let mut wrong = no_touching("data", Act::Stop);
	wrong.examples[1].gives = Some(Act::Stop);
	open.keep(wrong, None);
	assert!(matches!(
		open.failure(),
		Failure::Harness(HarnessFailure::Refused(problems)) if problems.len() == 2
	));
	assert!(open.again("").own.is_empty());
}

#[test]
fn a_softer_change_waits_for_a_yes_and_nothing_is_saved_before() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.keep(no_touching("data", Act::Warn), Some("g1"));
	let told = open.told();
	let [asked] = &told.softer[..] else {
		panic!("{:?}", told.softer);
	};
	assert_eq!(asked.new.as_ref().unwrap().limits()[0].act, Act::Warn);
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
	open.send(Command::AnswerSofter {
		number: asked.number,
		yes: false,
	});
	assert!(open.told().softer.is_empty());
	assert_eq!(open.act(REMOVE), Some(Act::Stop));

	open.send(Command::RemoveGuardrail(GuardrailId("g1".into())));
	let number = open.told().softer[0].number;
	// Closing Astreo is not a yes.
	assert!(open.again("").softer.is_empty());
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
	open.send(Command::AnswerSofter { number, yes: true });
	open.send(Command::RemoveGuardrail(GuardrailId("g1".into())));
	let number = open.told().softer[0].number;
	open.send(Command::AnswerSofter { number, yes: true });
	open.told();
	assert_eq!(open.act(REMOVE), None);
	open.again("");
	assert_eq!(open.act(REMOVE), None);
	// Its id is never given to another.
	open.keep(no_touching("data", Act::Stop), None);
	let told = open.told();
	assert_eq!(told.own[&open.project].as_ref().unwrap()[0].id.0, "g2");
}

#[test]
fn a_yes_is_only_for_what_the_person_read() {
	let open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.keep(no_touching("data", Act::Ask), Some("g1"));
	let first = open.told().softer[0].number;
	open.keep(no_touching("data", Act::Warn), Some("g1"));
	open.told();
	open.send(Command::AnswerSofter {
		number: first,
		yes: true,
	});
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
}

#[test]
fn one_of_all_projects_changed_from_one_of_them_is_softer() {
	let open = Open::new();
	open.keep(no_touching("data", Act::Stop), Some("leaving"));
	assert_eq!(open.told().softer[0].old.id.0, "leaving");
	assert_eq!(open.act("git push origin main"), Some(Act::Stop));
}

#[test]
fn a_harness_that_cannot_be_read_is_not_an_empty_one() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.again("UPDATE guardrails SET content = '{\"id\": \"g1\"}'");
	assert!(matches!(open.harness(), Err(StoreError::Damaged { .. })));
	// Nor is it written over.
	open.keep(no_touching("other", Act::Stop), None);
	assert!(matches!(
		open.failure(),
		Failure::Store(StoreError::Damaged { .. })
	));
	let told = open.again("UPDATE guardrails SET project = NULL");
	assert!(told.everywhere.is_err());
	assert!(told.of(ProjectId(99)).is_err());
	let told = open.again("ALTER TABLE guardrails RENAME TO lost");
	assert!(told.of(open.project).is_err());
}

#[test]
fn what_cannot_be_saved_does_not_change_what_holds() {
	let open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	let only_read = Message::Apply(Box::new(|state: &mut State| {
		let db = state.store.as_ref().unwrap().db();
		db.execute_batch("PRAGMA query_only = ON").unwrap();
	}));
	let engine = open.engine.as_ref().unwrap();
	engine.inbox.try_send(only_read).unwrap();
	open.send(Command::RemoveGuardrail(GuardrailId("g1".into())));
	let number = open.told().softer[0].number;
	open.send(Command::AnswerSofter { number, yes: true });
	open.failure();
	assert_eq!(open.act(REMOVE), Some(Act::Stop));
}

#[test]
fn a_project_takes_its_guardrails_with_it() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.send(Command::RemoveGuardrail(GuardrailId("g1".into())));
	open.told();
	open.send(Command::RemoveProject(open.project));
	let told = open.told();
	assert!(told.own.is_empty() && told.softer.is_empty());
	assert!(open.again("").own.is_empty());
}

#[test]
fn what_the_person_has_seen_is_not_new() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.send(Command::SeeGuardrails {
		project: open.project,
		area: Area::Data,
	});
	assert!(!open.told().own[&open.project].as_ref().unwrap()[0].new);
	let told = open.again("");
	assert!(!told.own[&open.project].as_ref().unwrap()[0].new);
}
