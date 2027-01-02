use crate::testing::heard;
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
	Command, Engine, Settings,
	engine::{Message, State},
	limits::{Act, Attempt, Example, Limit, NewScript, NewShow, NewSwatch, PathUse, Show, Watch},
	others::tests::apply,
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

	#[track_caller]
	fn until<T>(&self, wanted: impl FnMut(Update) -> Option<T>) -> T {
		heard(&self.updates, wanted)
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
		script: None,
		ends: None,
		show: None,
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
	assert_eq!(open.told().softer[0].id.0, "leaving");
	assert_eq!(open.act("git push origin main"), Some(Act::Stop));
}

#[test]
fn a_harness_that_cannot_be_read_is_not_an_empty_one() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.again("UPDATE guardrails SET content = '{\"id\": \"g1\"}'");
	assert!(matches!(open.harness(), Err(StoreError::Unread { .. })));
	// Nor is it written over.
	open.keep(no_touching("other", Act::Stop), None);
	assert!(matches!(
		open.failure(),
		Failure::Store(StoreError::Unread { .. })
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
	apply(open.engine.as_ref().unwrap(), State::forget_removed);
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

fn with_script(code: &str) -> Proposal {
	Proposal {
		name: "No text over 400 px".into(),
		area: Area::Reading,
		limits: Vec::new(),
		examples: Vec::new(),
		show: None,
		ends: None,
		script: Some(NewScript {
			file: "widths.sh".into(),
			code: code.into(),
		}),
	}
}

#[test]
fn a_program_waits_for_who_reads_it_whole() {
	let mut open = Open::new();
	let code = "grep -rq 'width: 9' src && exit 1\necho 'the widest, 380'\n";
	open.keep(with_script(code), None);
	let told = open.told();
	let asked = &told.softer[0];
	assert_eq!((asked.id.0.as_str(), &asked.old), ("g1", &None));
	assert!(asked.is_felt_in(open.project) && !asked.is_felt_in(ProjectId(99)));
	let Check::Script(script) = &asked.new.as_ref().unwrap().check else {
		panic!("{asked:?}");
	};
	assert_eq!(script.text(), code);
	assert!(told.own.is_empty());

	// Another one meanwhile is not the same one.
	open.keep(with_script("true"), None);
	let other = open.told().softer[1].clone();
	assert_eq!(other.id.0, "g2");
	open.send(Command::AnswerSofter {
		number: other.number,
		yes: false,
	});
	open.told();
	open.send(Command::AnswerSofter {
		number: asked.number,
		yes: true,
	});
	let told = open.told();
	assert!(told.softer.is_empty());
	assert_eq!(told.own[&open.project].as_ref().unwrap()[0].id.0, "g1");
	assert_eq!(open.again("").own, told.own);

	// Nor is it changed without them.
	open.keep(with_script("true"), Some("g1"));
	assert!(open.told().softer[0].old.is_some());
}

#[test]
fn a_program_that_hides_something_is_not_even_asked() {
	let open = Open::new();
	let refused = |script: NewScript| {
		open.keep(
			Proposal {
				script: Some(script),
				..with_script("")
			},
			None,
		);
		match open.failure() {
			Failure::Harness(HarnessFailure::Refused(problems)) => problems,
			failure => panic!("{failure:?}"),
		}
	};
	let named = |file: &str, code: &str| NewScript {
		file: file.into(),
		code: code.into(),
	};
	for file in [
		"../a.sh", "a/b.sh", ".a.sh", "a.exe", "a", "-c.sh", "a b.sh",
	] {
		assert_eq!(refused(named(file, "true")), [Problem::File(file.into())]);
	}
	assert_eq!(refused(named("a.sh", " \n")), [Problem::NoCode]);
	for code in ["true \u{202e}eurt", "a\u{200b}", "true\r rm"] {
		let code = format!("true\n{code}");
		assert_eq!(refused(named("a.sh", &code)), [Problem::Hidden(2)]);
	}
	let far = format!("true{}; rm -rf .", " ".repeat(300));
	assert_eq!(refused(named("a.sh", &far)), [Problem::Hidden(1)]);
}

#[test]
fn what_cannot_be_read_is_left_out_when_the_person_says_so() {
	let mut open = Open::new();
	open.keep(no_touching("data", Act::Stop), None);
	open.told();
	open.keep(no_touching("docs", Act::Stop), None);
	open.told();
	let told = open.again(
		"UPDATE guardrails SET content = '{\"name\": {\"own\": \"Nobody\"}}' WHERE id = 'g1';
		INSERT INTO guardrails (id, content) VALUES ('leaving', 'what')",
	);
	assert_eq!(told.damaged.len(), 2);
	assert_eq!(told.damaged[0].name, Some(Name::Own("Nobody".into())));
	assert!(told.of(open.project).is_err());

	open.send(Command::RepairHarness(Scope::Project(open.project)));
	let told = open.told();
	assert!(told.damaged.is_empty());
	assert_eq!(open.act(REMOVE), None);
	assert_eq!(open.act("rm docs/a.json"), Some(Act::Stop));
	// What Astreo brings is there again.
	assert_eq!(open.act("git push origin main"), Some(Act::Stop));
	open.keep(no_touching("data", Act::Stop), None);
	let told = open.told();
	assert_eq!(told.own[&open.project].as_ref().unwrap()[1].id.0, "g3");
}

#[test]
fn a_picture_says_what_its_program_checks_and_goes_when_it_changes() {
	let mut open = Open::new();
	let code = "grep -rqv '#2F7A4A' src && exit 1\necho 'sizes 11 13, Georgia, 390'\n";
	let pictured = |code: &str, show: NewShow| Proposal {
		show: Some(show),
		..with_script(code)
	};
	let colors = |color: &str| {
		NewShow::Colors(vec![NewSwatch {
			name: format!("Basil\u{202e} {}", "x".repeat(40)),
			color: color.into(),
		}])
	};
	let width = |pixels| NewShow::Width {
		pixels,
		title: "Recipes".into(),
	};
	let letter = |font: &str, sizes: &[u16]| NewShow::Letter {
		font: font.into(),
		sizes: sizes.to_vec(),
	};
	for wrong in [
		colors("#a65f3a"),
		colors("green"),
		width(39),
		width(380),
		letter("Arial", &[11]),
		letter("Georgia", &[11, 15]),
		letter("Georgia", &[]),
	] {
		open.keep(pictured(code, wrong.clone()), None);
		let failure = open.failure();
		let Failure::Harness(HarnessFailure::Refused(problems)) = &failure else {
			panic!("{wrong:?}: {failure:?}");
		};
		assert!(
			matches!(problems[..], [Problem::Picture(_)]),
			"{wrong:?}: {problems:?}"
		);
	}
	open.keep(
		Proposal {
			show: Some(width(390)),
			..no_touching("data", Act::Stop)
		},
		None,
	);
	open.failure();

	open.keep(pictured(code, colors("#2f7a4a")), None);
	let asked = open.told().softer[0].clone();
	let Some(Show::Colors(swatches)) = &asked.new.as_ref().unwrap().show else {
		panic!("{asked:?}");
	};
	assert_eq!(swatches[0].color, 0x2f7a4a);
	assert_eq!(swatches[0].name, format!("Basil {}", "x".repeat(18)));
	open.send(Command::AnswerSofter {
		number: asked.number,
		yes: true,
	});
	let told = open.told();
	let kept = &told.own[&open.project].as_ref().unwrap()[0];
	assert!(kept.show.is_some());
	assert_eq!(open.again("").own, told.own);

	// The rule changes and brings no picture: the one it had says nothing of it.
	open.keep(with_script("true"), Some("g1"));
	let asked = open.told().softer[0].clone();
	assert_eq!(asked.new.unwrap().show, None);
}

#[test]
fn what_was_said_of_a_project_and_cannot_be_read_lets_nothing_through() {
	let mut open = Open::new();
	let was = Settings::default();
	let mut to = was.clone();
	(to.permissions.opens_pull, to.permissions.searches) = (true, true);
	let was = Arc::new(was);
	open.send(Command::ChangeSettings { was, to });
	open.until(|update| match update {
		Update::Settings(settings) if settings.permissions.opens_pull => Some(()),
		_ => None,
	});
	let sql = format!(
		"INSERT INTO permissions (project, content) VALUES ({}, '{{\"plan\": 7}}')",
		open.project.0
	);
	open.again(&sql);
	let (send, receive) = async_channel::bounded(1);
	let project = open.project;
	let ask = Message::Apply(Box::new(move |state| {
		send.try_send(state.permissions(project)).unwrap();
	}));
	open.engine.as_ref().unwrap().inbox.try_send(ask).unwrap();
	let holds = receive.recv_blocking().unwrap();
	assert!(!holds.opens_pull && !holds.searches && !holds.starts_web);
	assert!(
		crate::plan::Delicate::ALL
			.iter()
			.all(|it| holds.asks_for(*it))
	);
}

#[test]
fn the_hosts_of_a_project_go_with_it_and_unread_ones_are_none() {
	let mut open = Open::new();
	let project = open.project;
	let gives = |open: &Open, host: &'static str| {
		let (send, receive) = async_channel::bounded(1);
		apply(open.engine.as_ref().unwrap(), move |state| {
			send.try_send(state.give_host_to_project(project, host))
				.unwrap();
		});
		receive.recv_blocking().unwrap()
	};
	let hosts = |told: &Harnesses| told.hosts_of(project).cloned().collect::<Vec<_>>();
	gives(&open, "docs.example.com").unwrap();
	gives(&open, "api.example.com").unwrap();
	let told = open.again("");
	assert_eq!(hosts(&told), ["api.example.com", "docs.example.com"]);

	// What was written by something else is not taken for what the person said.
	for wrong in [r#"["*.example.com"]"#, r#"["10.0.0.1"]"#, "what"] {
		let told = open.again(&format!("UPDATE hosts SET content = '{wrong}'"));
		assert!(told.hosts[&project].is_err(), "{wrong}");
		assert_eq!(hosts(&told), [] as [&str; 0]);
		assert!(gives(&open, "docs.example.com").is_err());
		assert!(told.of(project).is_ok());
	}
	open.send(Command::RepairHarness(Scope::Project(project)));
	assert!(open.told().hosts.is_empty());
	gives(&open, "docs.example.com").unwrap();
	assert_eq!(hosts(&open.again("")), ["docs.example.com"]);

	open.send(Command::RemoveProject(project));
	apply(open.engine.as_ref().unwrap(), State::forget_removed);
	assert!(open.told().hosts.is_empty());
	assert!(open.again("").hosts.is_empty());
}
