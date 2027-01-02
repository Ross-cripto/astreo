use std::{
	path::PathBuf,
	sync::{
		Arc,
		atomic::{AtomicUsize, Ordering},
	},
	time::{Duration, SystemTime},
};

use async_channel::Receiver;

use super::*;
use crate::{
	Agent, Changes, CodeText, Command, Engine, Entry, Fate, FileChange, LineChange, Need, Row,
	RowLine, Task, TaskId, TaskState, Ticks, Update,
	audit::What,
	engine::{Message, State},
	plan::{PlanRule, PlanState},
};

/// A file with a line for each of `rows`: `+` added, `-` removed, `~` and a count for a fold.
fn file(path: &str, rows: &str) -> FileChange {
	let (mut old, mut new) = (0, 0);
	let rows = rows.lines().map(|row| {
		let (sign, code) = row.split_at(1);
		let (number, change) = match sign {
			"~" => {
				let count: usize = code.parse().unwrap();
				old += count as u32;
				new += count as u32;
				return Row::Fold {
					count,
					inside: String::new(),
				};
			}
			"+" => {
				new += 1;
				(new, LineChange::Added)
			}
			"-" => {
				old += 1;
				(old, LineChange::Removed)
			}
			_ => {
				(old, new) = (old + 1, new + 1);
				(new, LineChange::Same)
			}
		};
		Row::Line(RowLine {
			number,
			change,
			code: CodeText {
				text: code.to_owned().into(),
				spans: Vec::new(),
			},
			words: Vec::new(),
		})
	});
	FileChange {
		path: path.into(),
		added: 1,
		removed: 0,
		read: false,
		rows: rows.collect(),
		fate: Fate::Modified,
		unshown: None,
		version: 1,
	}
}

fn changes(file: FileChange) -> Changes {
	Changes {
		files: vec![Arc::new(file)],
	}
}

const STEPS: &str = " import { Foto } from './Foto';
+const POR_HOJA = 12;
+for (const paso of pasos) {
+  hojas.push(paso);
+}
 return hojas;";

fn note(rows: std::ops::Range<usize>) -> Note {
	Note::new(&file("a.ts", STEPS), rows, "¿Y si son más?".into()).unwrap()
}

fn after(mut note: Note, rows: &str) -> Note {
	note.follow(&changes(file("a.ts", rows)));
	note
}

#[test]
fn a_note_goes_with_its_lines() {
	let moved = after(
		note(2..5),
		" import { Foto } from './Foto';
+// Lo que cabe
+// con letra normal
+const POR_HOJA = 12;
+for (const paso of pasos) {
+  hojas.push(paso);
+}
 return hojas;",
	);
	assert_eq!((moved.standing, moved.span()), (Standing::Here, (5, 7)));
}

#[test]
fn a_note_keeps_the_lines_that_are_left() {
	let left = after(
		note(2..5),
		" import { Foto } from './Foto';
+const POR_HOJA = 12;
+for (const paso of pasos) {
+  const hoja = paso;
+  hojas.push(paso);
+}
 return hojas;",
	);
	assert_eq!((left.standing, left.span()), (Standing::Here, (3, 6)));
	let less = after(
		note(2..5),
		" import { Foto } from './Foto';
+const POR_HOJA = 12;
+hojas.push(...pasos);
+  hojas.push(paso);
 return hojas;",
	);
	assert_eq!((less.standing, less.span()), (Standing::Here, (4, 4)));
	assert!(!less.is_about(3, LineChange::Added));
}

#[test]
fn a_note_says_when_its_lines_are_gone_and_comes_back_with_them() {
	let gone = after(
		note(1..2),
		" import { Foto } from './Foto';\n return hojas;",
	);
	assert_eq!((gone.standing, gone.span()), (Standing::Gone, (2, 2)));
	assert_eq!(after(gone, STEPS).standing, Standing::Here);
	let mut other = note(1..2);
	other.follow(&Changes::default());
	assert_eq!(other.standing, Standing::Gone);
}

#[test]
fn a_note_of_a_brace_does_not_take_any_other() {
	let brace = after(note(4..5), "+function otra() {\n+  return 1;\n+}");
	assert_eq!(brace.standing, Standing::Gone);
	let same = after(
		note(4..5),
		" if (foto) {
 }
+for (const paso of pasos) {
+  hojas.push(paso);
+}
 return hojas;",
	);
	assert_eq!((same.standing, same.span()), (Standing::Here, (5, 5)));
}

#[test]
fn of_two_lines_that_say_the_same_the_note_keeps_its_own() {
	let twice = " abrir();
+guardar(receta);
 cerrar();
 imprimir();
+guardar(receta);
 terminar();";
	let second = Note::new(&file("a.ts", twice), 4..5, "¿Otra vez?".into()).unwrap();
	let moved = after(second, &format!("+// uno\n+// dos\n+// tres\n{twice}"));
	assert_eq!(moved.span(), (8, 8));
}

#[test]
fn a_note_is_hidden_while_its_file_is_read_or_folded() {
	assert_eq!(after(note(2..4), "").standing, Standing::Hidden);
	let folded = after(note(2..4), " import { Foto } from './Foto';\n~9\n+otra");
	assert_eq!(folded.standing, Standing::Hidden);
	assert_eq!(folded.fold(&file("a.ts", " uno\n~9\n+otra")), Some(1));
}

#[test]
fn a_note_follows_its_file_to_another_name() {
	let mut file = file("b.ts", STEPS);
	file.fate = Fate::Renamed {
		from: "a.ts".into(),
	};
	let mut note = note(1..2);
	note.follow(&changes(file));
	assert_eq!(
		(note.standing, note.path.as_str()),
		(Standing::Here, "b.ts")
	);
}

#[test]
fn a_note_of_removed_lines_is_counted_in_the_old_file() {
	let before = " uno uno\n-dos dos\n tres tres";
	let note = Note::new(&file("a.ts", before), 1..2, "¿Seguro?".into()).unwrap();
	assert!(note.is_about(2, LineChange::Removed) && !note.is_about(2, LineChange::Added));
	let moved = after(note, "+cero cero\n uno uno\n-dos dos\n tres tres");
	assert_eq!((moved.standing, moved.span()), (Standing::Here, (2, 2)));
}

#[test]
fn the_numbers_of_both_sides_go_through_folds() {
	let numbers = file("a", " a\n+b\n~5\n-c\n d").numbers();
	let numbers: Vec<_> = numbers.iter().map(|it| (it.old, it.new)).collect();
	assert_eq!(
		numbers,
		[
			(Some(1), Some(1)),
			(None, Some(2)),
			(Some(2), Some(3)),
			(Some(7), None),
			(Some(8), Some(8))
		]
	);
}

/// An engine with a task, on a database in a folder that goes away with the test.
struct Open {
	folder: PathBuf,
	/// Nobody while it is closed.
	engine: Option<Engine>,
	updates: Receiver<Update>,
	task: TaskId,
}

impl Drop for Open {
	fn drop(&mut self) {
		std::fs::remove_dir_all(&self.folder).ok();
	}
}

impl Open {
	fn new() -> Self {
		static NEXT: AtomicUsize = AtomicUsize::new(0);
		let next = NEXT.fetch_add(1, Ordering::Relaxed);
		let name = format!("astreo-review-{}-{next}", std::process::id());
		let folder = std::env::temp_dir().join(name);
		std::fs::remove_dir_all(&folder).ok();
		std::fs::create_dir_all(folder.join("app")).unwrap();
		let (engine, updates) = Engine::open(&folder.join("astreo.db")).unwrap();
		let path = folder.join("app");
		let mut open = Self {
			folder,
			engine: Some(engine),
			updates,
			task: TaskId(0),
		};
		open.send(Command::AddProject { path });
		let project = open.until(|update| match update {
			Update::World(world) => world.projects.first().map(|project| project.id),
			_ => None,
		});
		open.run(move |state, _| state.make_task(project, "t".into(), Agent::Claude));
		open.task = open.until(|update| match update {
			Update::World(world) => world.tasks().next().map(|task| task.id),
			_ => None,
		});
		open
	}

	/// Closes it and opens it again, as the next day.
	fn again(&mut self) {
		self.engine = None;
		while self.updates.recv_blocking().is_ok() {}
		let (engine, updates) = Engine::open(&self.folder.join("astreo.db")).unwrap();
		(self.engine, self.updates) = (Some(engine), updates);
		self.send(Command::OpenTask(self.task));
	}

	fn send(&self, command: Command) {
		self.engine.as_ref().unwrap().send(command);
	}

	fn run(&self, change: impl FnOnce(&mut State, TaskId) + Send + 'static) {
		let task = self.task;
		let message = Message::Apply(Box::new(move |state: &mut State| change(state, task)));
		let engine = self.engine.as_ref().unwrap();
		engine.inbox.try_send(message).unwrap();
	}

	fn review(&self, command: ReviewCommand) {
		self.send(Command::Review(self.task, command));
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

	fn told(&self, ready: impl Fn(&Review) -> bool) -> Arc<Review> {
		self.until(|update| match update {
			Update::Review(_, review) if ready(&review) => Some(review),
			_ => None,
		})
	}

	/// The last message of the conversation, as the person reads it and as its agent does, and what
	/// there is to review then.
	fn sent(&self) -> (Sent, String, Arc<Review>) {
		let (mut review, mut last) = (Arc::<Review>::default(), None);
		self.until(|update| {
			match update {
				Update::Review(_, new) => review = new,
				Update::Conversation(_, conversation) => {
					last = conversation.entries.last().cloned()
				}
				_ => return None,
			}
			match &**last.as_ref()? {
				Entry::Person { text } => {
					let text = text.as_text()?;
					let sent = review.sent.get(text)?.clone();
					Some((sent, text.to_owned(), review.clone()))
				}
				_ => None,
			}
		})
	}

	fn failed(&self) {
		while !matches!(self.updates.recv_blocking(), Ok(Update::Failed(_))) {}
	}

	fn state(&self, wanted: impl Fn(&Task) -> bool) {
		self.until(|update| match update {
			Update::World(world) => world
				.task(self.task)
				.is_some_and(|task| wanted(task))
				.then_some(()),
			_ => None,
		});
	}
}

#[test]
fn notes_wait_together_and_are_sent_once() {
	let mut open = Open::new();
	open.run(|state, task| {
		state.set_changes(task, Arc::new(changes(file("a.ts", STEPS))));
	});
	open.review(ReviewCommand::AddNote(note(2..5)));
	open.review(ReviewCommand::AddNote(note(1..2)));
	let review = open.told(|review| review.notes.len() == 2);
	let first = review.notes[0].id;
	open.review(ReviewCommand::ChangeNote {
		note: first,
		text: "¿Y si no hay?".into(),
	});
	open.again();
	let review = open.told(|review| review.notes.len() == 2);
	assert_eq!(review.notes[0].text, "¿Y si no hay?");

	open.review(ReviewCommand::SendNotes);
	let (sent, text, _) = open.sent();
	let Sent::Notes(sent) = sent else {
		panic!("{sent:?}");
	};
	let lines: Vec<_> = sent.iter().map(|note| note.lines).collect();
	assert_eq!(lines, [(2, 2), (3, 5)]);
	assert!(text.contains("## Note 1: a.ts, lines 3-5\n\n```ts\nfor (const paso of pasos) {\n"));
	open.again();
	let (sent, _, review) = open.sent();
	assert!(matches!(sent, Sent::Notes(_)));
	assert_eq!(review.notes.len(), 2);
	assert!(review.notes.iter().all(|note| note.sent));

	// The agent did what one of them asked, and its lines are not there any more.
	open.run(|state, task| {
		let rows = STEPS.replace("+const POR_HOJA = 12;\n", "");
		state.set_changes(task, Arc::new(changes(file("a.ts", &rows))));
	});
	let review = open.told(|review| review.notes.len() == 1);
	assert_eq!(
		(review.notes[0].id, review.notes[0].span()),
		(first, (2, 4))
	);
	open.review(ReviewCommand::RemoveNote(first));
	open.again();
	open.told(|review| review.notes.is_empty());
}

#[test]
fn what_happened_is_kept_without_what_it_made_old() {
	let mut open = Open::new();
	open.run(|state, task| {
		let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
		let edited = |path: &str| What::Edited { path: path.into() };
		state.add_fact(task, at(1), edited("a.ts"));
		state.add_fact(task, at(2), edited("b.ts"));
		state.add_fact(task, at(3), edited("a.ts"));
	});
	open.told(|review| review.audit.is_some());
	open.again();
	open.run(|state, task| {
		state.plan(task);
		let log = &state.data.reviews[&task].facts.log;
		let paths: Vec<_> = log.iter().map(|fact| &fact.what).collect();
		let edited = |path: &str| What::Edited { path: path.into() };
		assert_eq!(paths, [&edited("b.ts"), &edited("a.ts")]);
		state.say(task, "ok".into());
	});
	open.until(|update| {
		matches!(update, Update::Conversation(_, c) if !c.entries.is_empty()).then_some(())
	});
}

#[test]
fn a_plan_waits_for_the_person_and_goes_back_with_what_they_ask() {
	const PLAN: &str = r#"{"parts": [{"what": "Pagar"}, {"what": "Devolver"}],
		"files": ["a.ts"], "touches": ["payments"]}"#;
	let mut open = Open::new();
	open.run(|state, task| {
		let plan = crate::plan::Plan::read(PLAN, None, &PlanRule::default()).unwrap();
		state.set_plan(task, plan);
	});
	open.state(|task| task.state == TaskState::Waiting(Need::Plan));
	open.again();
	open.told(|review| review.plan.is_some());
	open.review(ReviewCommand::ApprovePlan { version: 7 });
	open.review(ReviewCommand::CommentPlan {
		version: 1,
		part: Some(1),
		text: "Solo enteras".into(),
	});
	open.state(|task| task.state == TaskState::Paused);
	let review = open.told(|review| {
		let plan = review.plan.as_ref().unwrap();
		plan.state == PlanState::Returned
	});
	assert_eq!(review.plan.as_ref().unwrap().comments.len(), 1);
	let (sent, text, _) = open.sent();
	let part = Some("Devolver".into());
	let wanted = "Solo enteras".into();
	assert_eq!(sent, Sent::Comment { part, text: wanted });
	assert!(text.contains("about «Devolver»"));
	open.review(ReviewCommand::ApprovePlan { version: 1 });
	assert_eq!(open.sent().0, Sent::Approved);
}

#[test]
fn the_ticks_are_there_to_start_looking_again() {
	let mut open = Open::new();
	open.run(|state, task| {
		state.set_changes(task, Arc::new(changes(file("a.ts", STEPS))));
	});
	open.send(Command::MarkRead {
		task: open.task,
		path: "a.ts".into(),
		read: true,
	});
	open.again();
	open.run(|state, task| {
		assert_eq!(state.ticks(task), Ticks::from([("a.ts".into(), 1)]));
		state.say(task, "ok".into());
	});
	open.until(|update| {
		matches!(update, Update::Conversation(_, c) if !c.entries.is_empty()).then_some(())
	});
}

#[test]
fn a_changed_line_goes_beside_what_it_is_now() {
	let changed = file(
		"src/Steps.tsx",
		"-function steps(list) {\n+const PER_SHEET = 12;\n+\n+function steps(list, from = 1) {\n \n~4\n-one\n-two\n+three",
	);
	let columns = [
		(None, Some(1)),
		(None, Some(2)),
		(Some(0), Some(3)),
		(Some(4), Some(4)),
		(Some(5), Some(5)),
		(Some(6), Some(8)),
		(Some(7), None),
	];
	assert_eq!(changed.columns(), columns);
}

#[test]
fn the_agent_answers_a_note_on_its_lines_and_it_is_written_under_again() {
	let mut open = Open::new();
	open.run(|state, task| {
		state.set_changes(task, Arc::new(changes(file("a.ts", STEPS))));
	});
	open.review(ReviewCommand::AddNote(note(1..2)));
	let first = open.told(|review| review.notes.len() == 1).notes[0].id;
	open.review(ReviewCommand::SendNotes);
	let (_, text, _) = open.sent();
	assert!(text.contains(&format!("## Note {}: a.ts", first.0)));

	// The agent changes the lines first and answers after, about a note that is not one too.
	open.run(|state, task| {
		let rows = STEPS.replace("+const POR_HOJA = 12;\n", "");
		state.set_changes(task, Arc::new(changes(file("a.ts", &rows))));
	});
	open.told(|review| review.notes.is_empty());
	let handed = tempfile::tempdir().unwrap();
	let file = handed.path().join("answers.json");
	let json = format!(
		r#"{{"answers": [{{"note": {}, "text": "It was not used"}}, {{"note": 99, "text": "?"}}]}}"#,
		first.0
	);
	std::fs::write(&file, json).unwrap();
	let folder = handed.path().to_owned();
	open.run(move |state, task| state.take_answers(task, &folder).unwrap());
	let review = open.told(|review| !review.notes.is_empty());
	assert_eq!(review.notes.len(), 1);
	assert_eq!(review.notes[0].answer.as_deref(), Some("It was not used"));
	assert!(!file.exists());

	// It is kept, and what is written under it takes along what was said.
	open.again();
	let review = open.told(|review| !review.notes.is_empty());
	let mut reply = review.notes[0].reply();
	reply.text = "¿Seguro?".into();
	open.review(ReviewCommand::AddNote(reply));
	open.review(ReviewCommand::SendNotes);
	let (_, text, _) = loop {
		let sent = open.sent();
		if sent.1.contains("¿Seguro?") {
			break sent;
		}
	};
	assert!(text.contains(r#"you answered: "It was not used""#));
}

#[test]
fn a_note_does_not_jump_to_another_line_that_says_the_same() {
	let rows = |first: &str| {
		format!(
			"+fn one() {{\n+  prepare();\n+  {first};\n+  finish();\n+}}\n+fn two() {{\n+  other();\n+  return null;\n+  last();\n+}}"
		)
	};
	let note = Note::new(&file("a.ts", &rows("return null")), 2..3, "why?".into()).unwrap();
	assert_eq!(after(note.clone(), &rows("return null")).span(), (3, 3));
	let changed = after(note, &rows("return list"));
	assert_eq!(changed.standing, Standing::Gone);
}

#[test]
fn the_number_of_a_note_is_not_given_again_nor_one_that_cannot_be_read_lost() {
	let mut open = Open::new();
	open.run(|state, task| {
		state.set_changes(task, Arc::new(changes(file("a.ts", STEPS))));
	});
	let id = |open: &Open| open.told(|review| review.notes.len() == 1).notes[0].id;
	open.review(ReviewCommand::AddNote(note(1..2)));
	let first = id(&open);
	open.review(ReviewCommand::RemoveNote(first));
	open.review(ReviewCommand::AddNote(note(1..2)));
	let second = id(&open);
	assert!(second.0 > first.0);

	open.run(|state, _| {
		let db = state.store.as_ref().unwrap().db();
		db.execute_batch("UPDATE notes SET content = '{}'").unwrap();
	});
	open.again();
	open.failed();
	open.review(ReviewCommand::AddNote(note(1..2)));
	assert!(id(&open).0 > second.0);
	open.run(|state, _| {
		let db = state.store.as_ref().unwrap().db();
		let kept = db.query_row("SELECT count(*) FROM notes", [], |row| row.get(0));
		assert_eq!(kept, Ok(2));
	});
	open.again();
	open.failed();
}

#[test]
fn a_note_that_could_not_be_written_is_tried_again() {
	let mut open = Open::new();
	let only_read = |open: &Open, on: bool| {
		open.run(move |state, _| {
			let db = state.store.as_ref().unwrap().db();
			db.execute_batch(&format!("PRAGMA query_only = {on}"))
				.unwrap();
		});
	};
	only_read(&open, true);
	open.review(ReviewCommand::AddNote(note(1..2)));
	open.failed();
	only_read(&open, false);
	open.again();
	open.told(|review| review.notes.len() == 1);
}
