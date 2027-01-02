//! A commit keeps its task once git can't tell it any more.

use std::{
	task::{Context, Waker},
	thread,
	time::{Duration, Instant},
};

use async_channel::Receiver;
use rusqlite::{Connection, params};

use super::*;
use crate::{engine::State, others::tests::apply};

/// A project with a task that made two commits on `soup`, in a database of its own.
struct Kitchen {
	project: Folder,
	copies: Folder,
	data: Folder,
	id: ProjectId,
}

impl Kitchen {
	fn new() -> Self {
		let project = Folder::repository();
		project.git(&["config", "user.email", "ana"]);
		project.write("soup.rs", "one\ntwo\nthree\n");
		project.commit("first");
		let copies = Folder::new();
		let copy = copies.path().join("copy");
		let name = copy.to_str().unwrap();
		project.git(&["worktree", "add", "-q", "-b", "soup", name]);
		copies.write("copy/soup.rs", "one\n2\nthree\n");
		git_in(&copy, &["commit", "-qam", "salt it"]);
		copies.write("copy/pan.rs", "pan\n");
		git_in(&copy, &["add", "-A"]);
		git_in(&copy, &["commit", "-qm", "bring a pan"]);

		let data = Folder::new();
		let (engine, updates) = Engine::open(&data.path().join("astreo.db")).unwrap();
		engine.send(Command::AddProject {
			path: project.path().into(),
		});
		let id = loop {
			if let Update::Added(id) = updates.recv_blocking().unwrap() {
				break id;
			}
		};
		shut(&engine);
		let kitchen = Self {
			project,
			copies: copies,
			data,
			id,
		};
		let state = serde_json::to_string(&TaskState::Done).unwrap();
		let agent = serde_json::to_string(&Agent::Codex).unwrap();
		kitchen
			.db()
			.execute(
				"INSERT INTO tasks (id, project, title, agent, state, changed_at, branch, position)
				VALUES (7, ?1, 'Make the soup', ?2, ?3, 0, 'soup', 0)",
				params![id.0, agent, state],
			)
			.unwrap();
		kitchen
	}

	fn db(&self) -> Connection {
		Connection::open(self.data.path().join("astreo.db")).unwrap()
	}

	fn open(&self) -> (Engine, Receiver<Update>) {
		Engine::open(&self.data.path().join("astreo.db")).unwrap()
	}

	/// The history of the project as the window gets it: the title of the task of each commit.
	fn history(&self, engine: &Engine, updates: &Receiver<Update>) -> Vec<(String, bool)> {
		let of = CodeOf::Project(self.id);
		open(engine, of);
		ask(engine, of, CodeCommand::History);
		let list = next_history(updates);
		let commits = list.commits.iter();
		commits
			.map(|signed| (signed.commit.summary.clone(), signed.by.task.is_some()))
			.collect()
	}

	fn wait_for_kept(&self, count: i64) {
		let db = self.db();
		let began = Instant::now();
		loop {
			let kept: i64 = db
				.query_row("SELECT COUNT(*) FROM task_commits", [], |row| row.get(0))
				.unwrap();
			if kept == count {
				return;
			}
			assert!(began.elapsed() < Duration::from_secs(20), "{kept} kept");
			thread::sleep(Duration::from_millis(10));
		}
	}

	fn head(&self, revision: &str) -> String {
		let said = crate::project::cli::git(self.project.path(), &["rev-parse", revision]).unwrap();
		String::from_utf8(said).unwrap().trim().to_owned()
	}

	/// As when GitHub says what the pull request was merged into.
	fn merged_into(&self, commit: &str) {
		self.db()
			.execute(
				"INSERT INTO task_commits (task, commit_id, merged) VALUES (7, ?1, 1)",
				[commit],
			)
			.unwrap();
	}

	fn forget_branch(&self) {
		let copy = self.copies.path().join("copy");
		let copy = copy.to_str().unwrap();
		self.project.git(&["worktree", "remove", "--force", copy]);
		self.project.git(&["branch", "-qD", "soup"]);
	}
}

/// Lets the database go, for another engine to open it.
fn shut(engine: &Engine) {
	let mut closed = std::pin::pin!(engine.close());
	let mut context = Context::from_waker(Waker::noop());
	while closed.as_mut().poll(&mut context).is_pending() {
		thread::sleep(Duration::from_millis(2));
	}
}

fn of_task(list: &[(String, bool)]) -> Vec<&str> {
	let mine = list.iter().filter(|(_, is_of_it)| *is_of_it);
	mine.map(|(summary, _)| summary.as_str()).collect()
}

#[test]
fn closing_a_task_and_merging_it_by_hand_keeps_its_commits() {
	let kitchen = Kitchen::new();
	let (engine, updates) = kitchen.open();
	engine.send(Command::CloseTask(TaskId(7)));
	kitchen.wait_for_kept(2);
	kitchen
		.project
		.git(&["merge", "-q", "--no-ff", "soup", "-m", "merge it"]);
	// Anyone can write this, and it makes the commit of no task.
	let lie = "more (#7)\n\nCo-Authored-By: Claude <noreply@anthropic.com>";
	kitchen
		.project
		.git(&["commit", "-q", "--allow-empty", "-m", lie]);
	let list = kitchen.history(&engine, &updates);
	assert_eq!(of_task(&list), ["bring a pan", "salt it"]);

	let path = "soup.rs".to_owned();
	let of = CodeOf::Project(kitchen.id);
	ask(&engine, of, CodeCommand::Blame { path });
	let blame = wait(&updates, |update| match update {
		CodeUpdate::Blame { blame, .. } => Some(blame.unwrap()),
		_ => None,
	});
	let second = &blame.parts[blame.lines[1].unwrap() as usize];
	assert_eq!(second.by.task, Some((TaskId(7), "Make the soup".into())));

	// Removing the project leaves nothing of it.
	engine.send(Command::RemoveProject(kitchen.id));
	apply(&engine, State::forget_removed);
	kitchen.wait_for_kept(0);
}

#[test]
fn a_merge_commit_brings_what_the_branch_had() {
	let kitchen = Kitchen::new();
	kitchen
		.project
		.git(&["merge", "-q", "--no-ff", "soup", "-m", "merge it"]);
	kitchen.merged_into(&kitchen.head("HEAD"));
	kitchen.forget_branch();
	let (engine, updates) = kitchen.open();
	let list = kitchen.history(&engine, &updates);
	assert_eq!(of_task(&list), ["merge it", "bring a pan", "salt it"]);
}

#[test]
fn a_squash_is_only_the_commit_it_was_merged_into() {
	let kitchen = Kitchen::new();
	kitchen.project.write("salt", "salt\n");
	kitchen.project.commit("somebody else");
	kitchen.project.git(&["merge", "-q", "--squash", "soup"]);
	kitchen.project.git(&["commit", "-qm", "the soup"]);
	// Merged before git here had it, and found once it does.
	kitchen.merged_into(&kitchen.head("HEAD"));
	kitchen.forget_branch();
	let (engine, updates) = kitchen.open();
	let list = kitchen.history(&engine, &updates);
	assert_eq!(of_task(&list), ["the soup"]);
}

#[test]
fn a_rebase_keeps_thecopies_of_the_commits_of_the_task() {
	let kitchen = Kitchen::new();
	// What is seen while the task is open is kept.
	let (engine, updates) = kitchen.open();
	assert_eq!(kitchen.history(&engine, &updates).len(), 1);
	let of = CodeOf::Project(kitchen.id);
	ask(
		&engine,
		of,
		CodeCommand::Open {
			branch: Some("soup".into()),
		},
	);
	ask(&engine, of, CodeCommand::History);
	next_history(&updates);
	kitchen.wait_for_kept(2);
	shut(&engine);

	kitchen.project.write("salt", "salt\n");
	kitchen.project.commit("somebody else");
	kitchen.project.git(&["cherry-pick", "soup~1", "soup"]);
	kitchen.merged_into(&kitchen.head("HEAD"));
	kitchen.forget_branch();
	let (engine, updates) = kitchen.open();
	let list = kitchen.history(&engine, &updates);
	assert_eq!(of_task(&list), ["bring a pan", "salt it"]);
}
