mod hostile;
mod kept;

use crate::testing::heard;
use std::time::SystemTime;

use async_channel::Receiver;

use super::*;
use crate::{
	Command, Data, Engine, Look, Origin, Project, Task, TaskState, Update, World,
	project::testing::{Folder, git_in},
};

const PROJECT: CodeOf = CodeOf::Project(ProjectId(1));
const TASK: CodeOf = CodeOf::Task(TaskId(7));

/// The engine with a project in `folder` and a task of it on the branch `soup`.
fn engine(folder: &Folder) -> (Engine, Receiver<Update>) {
	let task = Task {
		id: TaskId(7),
		project: ProjectId(1),
		title: "Make the soup".into(),
		agent: Agent::Codex,
		state: TaskState::Done,
		changed_at: SystemTime::UNIX_EPOCH,
		branch: Some("soup".into()),
	};
	let project = Project {
		id: ProjectId(1),
		name: "recipes".into(),
		path: folder.path().into(),
		look: Look::ALL[0],
		origin: Origin::Own,
		missing: false,
		git: true,
		tasks: vec![Arc::new(task)],
	};
	Engine::start(Data {
		world: World {
			projects: vec![Arc::new(project)],
			..World::default()
		},
		..Data::default()
	})
}

fn ask(engine: &Engine, of: CodeOf, command: CodeCommand) {
	engine.send(Command::Code(of, command));
}

fn open(engine: &Engine, of: CodeOf) {
	ask(engine, of, CodeCommand::Open { branch: None });
}

fn file(path: &str) -> CodeCommand {
	CodeCommand::File { path: path.into() }
}

/// The first answer that `pick` takes.
#[track_caller]
fn wait<T>(updates: &Receiver<Update>, mut pick: impl FnMut(CodeUpdate) -> Option<T>) -> T {
	heard(updates, |update| match update {
		Update::Code(_, update) => pick(update),
		_ => None,
	})
}

fn files_with_marks(updates: &Receiver<Update>, count: usize) -> Arc<CodeFiles> {
	wait(updates, |update| match update {
		CodeUpdate::Files(files) => files.ok().filter(|files| files.marks.len() == count),
		_ => None,
	})
}

fn next_file(updates: &Receiver<Update>) -> Arc<CodeFile> {
	wait(updates, |update| match update {
		CodeUpdate::File(file) => Some(file),
		_ => None,
	})
}

fn next_history(updates: &Receiver<Update>) -> Arc<CommitList> {
	wait(updates, |update| match update {
		CodeUpdate::History(list) => Some(list.unwrap()),
		_ => None,
	})
}

/// `main` with a soup, and a branch where a task changed it in a folder of its own.
fn kitchen() -> (Folder, Folder) {
	let project = Folder::repository();
	project.git(&["config", "user.email", "ana"]);
	project.write("soup.rs", "one\ntwo\nthree\n");
	project.write("salt", "salt\n");
	project.commit("first");
	let copies = Folder::new();
	let copy = copies.path().join("copy");
	let copy_name = copy.to_str().unwrap();
	project.git(&["worktree", "add", "-q", "-b", "soup", copy_name]);
	copies.write("copy/soup.rs", "one\n2\nthree\nfour\n");
	git_in(&copy, &["commit", "-qam", "change the soup"]);
	copies.write("copy/pan.rs", "pan\n");
	(project, copies)
}

#[test]
fn a_task_is_looked_at_where_it_works() {
	let (project, _copies) = kitchen();
	let (engine, updates) = engine(&project);
	open(&engine, TASK);
	let files = files_with_marks(&updates, 2);
	assert_eq!(files.branch.as_deref(), Some("soup"));
	assert_eq!(files.branches.len(), 2);
	assert_eq!(files.marks["soup.rs"], Mark::Changed);
	assert_eq!(files.marks["pan.rs"], Mark::New);

	ask(&engine, TASK, file("soup.rs"));
	let soup = next_file(&updates);
	assert_eq!(soup.lines().len(), 4);
	assert_eq!(soup.bars, [(2, Mark::Changed), (4, Mark::New)]);
	ask(&engine, TASK, file("pan.rs"));
	assert_eq!(next_file(&updates).bars, []);

	// The project's own folder is as it was.
	open(&engine, PROJECT);
	ask(&engine, PROJECT, file("soup.rs"));
	let soup = next_file(&updates);
	assert_eq!((soup.lines().len(), soup.rows.len()), (3, 0));
}

#[test]
fn a_branch_without_a_folder_is_looked_at_too() {
	let (project, _copies) = kitchen();
	let (engine, updates) = engine(&project);
	let branch = Some("soup".into());
	ask(&engine, PROJECT, CodeCommand::Open { branch });
	let files = files_with_marks(&updates, 1);
	assert_eq!(files.branch.as_deref(), Some("soup"));
	assert_eq!(files.tree.find("pan", 10), [] as [&str; 0]);
	ask(&engine, PROJECT, file("soup.rs"));
	assert_eq!(next_file(&updates).lines().len(), 4);
}

#[test]
fn only_what_was_asked_last_is_told() {
	let (project, _copies) = kitchen();
	let (engine, updates) = engine(&project);
	open(&engine, PROJECT);
	for path in ["soup.rs", "nothing", "salt"] {
		ask(&engine, PROJECT, file(path));
	}
	assert_eq!(next_file(&updates).path, "salt");

	// What was closed is not told, and what is the same comes as the same picture.
	ask(&engine, PROJECT, file("soup.rs"));
	ask(&engine, PROJECT, CodeCommand::Close);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, file("salt"));
	let salt = next_file(&updates);
	assert_eq!(salt.path, "salt");
	open(&engine, PROJECT);
	ask(&engine, PROJECT, file("salt"));
	assert!(Arc::ptr_eq(&salt, &next_file(&updates)));
}

#[test]
fn history_says_who_made_each_commit() {
	let (project, _copies) = kitchen();
	let (engine, updates) = engine(&project);
	open(&engine, TASK);
	ask(&engine, TASK, CodeCommand::History);
	let list = next_history(&updates);
	let [change, first] = &*list.commits else {
		panic!("expected two commits");
	};
	assert_eq!(change.by.task, Some((TaskId(7), "Make the soup".into())));
	assert_eq!(change.by.agent, Some(Agent::Codex));
	assert!(first.by.is_person && first.by.task.is_none() && first.by.agent.is_none());

	let commit = change.commit.id.clone();
	let path = "soup.rs".to_owned();
	ask(&engine, TASK, CodeCommand::CommitFile { commit, path });
	let soup = wait(&updates, |update| match update {
		CodeUpdate::CommitFile { file, .. } => Some(file),
		_ => None,
	});
	assert_eq!(soup.rows.len(), 5);

	let signed = "salt it\n\nCo-Authored-By: Claude <noreply@anthropic.com>";
	project.git(&["commit", "-q", "--allow-empty", "-m", signed]);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	let list = next_history(&updates);
	assert_eq!(list.commits[0].by.agent, Some(Agent::Claude));

	let path = "soup.rs".to_owned();
	ask(&engine, TASK, CodeCommand::Blame { path });
	let blame = wait(&updates, |update| match update {
		CodeUpdate::Blame { blame, .. } => Some(blame.unwrap()),
		_ => None,
	});
	let tasks: Vec<_> = blame
		.lines
		.iter()
		.map(|part| blame.parts[part.unwrap() as usize].by.task.is_some())
		.collect();
	assert_eq!(tasks, [false, true, false, true]);
}

#[test]
fn history_comes_in_pages() {
	let project = Folder::repository();
	for number in 0..70 {
		let message = number.to_string();
		project.git(&["commit", "-q", "--allow-empty", "-m", &message]);
	}
	let (engine, updates) = engine(&project);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	let list = next_history(&updates);
	assert!(list.more && list.commits.len() == 60);
	ask(&engine, PROJECT, CodeCommand::MoreHistory);
	let list = next_history(&updates);
	assert!(!list.more && list.commits.len() == 70);
	// To look again does not lose what was already seen.
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	assert!(Arc::ptr_eq(&list, &next_history(&updates)));
}

#[test]
fn looking_again_does_not_lose_the_next_page() {
	let project = Folder::repository();
	for number in 0..70 {
		let message = number.to_string();
		project.git(&["commit", "-q", "--allow-empty", "-m", &message]);
	}
	let (engine, updates) = engine(&project);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	assert!(next_history(&updates).more);
	ask(&engine, PROJECT, CodeCommand::MoreHistory);
	ask(&engine, PROJECT, CodeCommand::History);
	assert_eq!(next_history(&updates).commits.len(), 70);

	let (engine, updates) = self::engine(&project);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	assert!(next_history(&updates).more);
	ask(&engine, PROJECT, CodeCommand::MoreHistory);
	open(&engine, PROJECT);
	ask(&engine, PROJECT, CodeCommand::History);
	assert_eq!(next_history(&updates).commits.len(), 70);
}

#[test]
fn a_folder_without_git_has_files_only() {
	let project = Folder::new();
	project.write("a/b", "x\n");
	let (engine, updates) = engine(&project);
	open(&engine, PROJECT);
	let files = files_with_marks(&updates, 0);
	assert!(!files.git && files.tree.len() == 1);
	ask(&engine, PROJECT, file("a/b"));
	assert_eq!(next_file(&updates).lines().len(), 1);
	ask(&engine, PROJECT, CodeCommand::History);
	let list = wait(&updates, |update| match update {
		CodeUpdate::History(list) => Some(list),
		_ => None,
	});
	assert_eq!(list, Err(Error::NotARepository));
}

#[test]
fn a_fold_opens_with_the_lines_behind_it() {
	let text: Arc<[CodeText]> = (1..=30)
		.map(|number: u32| CodeText {
			text: number.to_string().into(),
			spans: Vec::new(),
		})
		.collect();
	let fold = |count| Row::Fold {
		count,
		inside: String::new(),
	};
	let line = |number, change| {
		Row::Line(RowLine {
			number,
			change,
			code: CodeText::default(),
			words: Vec::new(),
		})
	};
	let file = CodeFile {
		path: "a".into(),
		content: Ok(FileContent::Text {
			lines: text,
			encoding: Encoding::Utf8,
		}),
		rows: vec![
			fold(9),
			line(10, LineChange::Removed),
			line(10, LineChange::Added),
			fold(20),
		],
		bars: Vec::new(),
	};
	let opened = file.behind(&file.rows, 3);
	assert_eq!(opened.len(), 20);
	assert!(matches!(&opened[0], Row::Line(line) if line.number == 11 && &*line.code.text == "11"));
}
