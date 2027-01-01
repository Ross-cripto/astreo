//! What each task spent, day by day, and how it ended: what the pages of its project are made of.

use std::{
	collections::HashMap,
	ffi::OsString,
	os::unix::ffi::OsStringExt,
	path::PathBuf,
	time::{Duration, SystemTime},
};

use rusqlite::{OptionalExtension, params};

use super::{
	Store, StoreError,
	records::{from_json, stamp, time, to_json},
};
use crate::{
	Agent, ProjectId, Task, TaskId, TaskState,
	desk::Kept,
	project::{ClosedTask, Closing, Day, Finished, Lines, Model, TaskUse, Use, day_of},
};

impl Store {
	/// Adds to what a task spent that day. One whose project was removed in between is no more.
	pub(crate) fn add_use(&self, task: TaskId, used: Use) -> Result<(), StoreError> {
		self.db
			.prepare_cached(
				"INSERT INTO task_use (task, day, tokens, worked)
				SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)
				ON CONFLICT (task, day) DO UPDATE SET
					tokens = tokens + excluded.tokens, worked = worked + excluded.worked",
			)?
			.execute(params![
				task.0,
				used.day.to_string(),
				i64::try_from(used.tokens).unwrap_or(i64::MAX),
				i64::try_from(used.worked.as_millis()).unwrap_or(i64::MAX),
			])?;
		Ok(())
	}

	/// What every task of a project spent, also the closed ones.
	pub(crate) fn uses(&self, project: ProjectId) -> Result<Vec<TaskUse>, StoreError> {
		let mut days: HashMap<TaskId, Vec<Use>> = HashMap::new();
		let mut query = self.db.prepare_cached(
			"SELECT task, day, tokens, worked FROM task_use
			WHERE task IN (SELECT id FROM tasks WHERE project = ?1) ORDER BY task, day",
		)?;
		let mut rows = query.query([project.0])?;
		while let Some(row) = rows.next()? {
			// A day this version can't read is left out, not the whole project.
			let Ok(day) = row.get::<_, String>(1)?.parse::<Day>() else {
				continue;
			};
			days.entry(TaskId(row.get(0)?)).or_default().push(Use {
				day,
				tokens: row.get::<_, i64>(2)?.max(0) as u64,
				worked: Duration::from_millis(row.get::<_, i64>(3)?.max(0) as u64),
			});
		}
		let uses = self
			.db
			.prepare_cached(
				"SELECT id, title, agent, state, changed_at, closed_at, closed_how, asked_changes
				FROM tasks WHERE project = ?1 ORDER BY id",
			)?
			.query_map([project.0], |row| {
				let task = TaskId(row.get(0)?);
				let state: TaskState = from_json(row, 3)?;
				let closed: Option<i64> = row.get(5)?;
				let discarded = closed.is_some() && closing(row.get(6)?) == Closing::Discarded;
				// A finished task stays in the list for days before it is closed.
				let finished = match state {
					TaskState::Done => Some(row.get(4)?),
					_ => closed,
				};
				Ok(TaskUse {
					task,
					title: row.get(1)?,
					agent: from_json(row, 2)?,
					discarded,
					finished: finished
						.filter(|_| !discarded)
						.map(|at| {
							Ok::<_, rusqlite::Error>(Finished {
								day: day_of(time(at)),
								asked_changes: row.get(7)?,
							})
						})
						.transpose()?,
					days: days.remove(&task).unwrap_or_default(),
				})
			})?
			.collect::<Result<_, _>>()?;
		Ok(uses)
	}

	/// The closed tasks of a project, the last one first.
	pub(crate) fn closed_tasks(&self, project: ProjectId) -> Result<Vec<ClosedTask>, StoreError> {
		let closed = self
			.db
			.prepare_cached(
				"SELECT id, title, agent, closed_how, closed_at, added, removed FROM tasks
				WHERE project = ?1 AND closed_at IS NOT NULL ORDER BY closed_at DESC, id DESC",
			)?
			.query_map([project.0], |row| {
				let added: Option<i64> = row.get(5)?;
				let removed: Option<i64> = row.get(6)?;
				Ok(ClosedTask {
					task: TaskId(row.get(0)?),
					title: row.get(1)?,
					agent: from_json(row, 2)?,
					how: closing(row.get(3)?),
					at: time(row.get(4)?),
					lines: added.zip(removed).map(|(added, removed)| Lines {
						added: added.max(0) as u64,
						removed: removed.max(0) as u64,
					}),
				})
			})?
			.collect::<Result<_, _>>()?;
		Ok(closed)
	}

	pub(crate) fn note_closing(&self, task: TaskId, how: Closing) -> Result<(), StoreError> {
		// The moment too, so the page read right after has it even if the next save fails.
		self.db
			.prepare_cached("UPDATE tasks SET closed_how = ?2, closed_at = ?3 WHERE id = ?1")?
			.execute(params![task.0, to_json(&how), stamp(SystemTime::now())])?;
		Ok(())
	}

	/// It closed by itself once, and the person wanted it back.
	pub(crate) fn was_brought_back(&self, task: TaskId) -> Result<bool, StoreError> {
		Ok(self
			.db
			.prepare_cached(
				"SELECT 1 FROM tasks WHERE id = ?1 AND closed_at IS NULL AND closed_how = ?2",
			)?
			.exists(params![task.0, to_json(&Closing::ByItself)])?)
	}

	pub(crate) fn note_changes_asked(&self, task: TaskId) -> Result<(), StoreError> {
		self.db
			.prepare_cached("UPDATE tasks SET asked_changes = 1 WHERE id = ?1")?
			.execute([task.0])?;
		Ok(())
	}

	pub(crate) fn note_lines(&self, task: TaskId, lines: Lines) -> Result<(), StoreError> {
		self.db
			.prepare_cached("UPDATE tasks SET added = ?2, removed = ?3 WHERE id = ?1")?
			.execute(params![task.0, lines.added as i64, lines.removed as i64])?;
		Ok(())
	}

	/// A closed task, to bring it back.
	pub(crate) fn closed_task(&self, task: TaskId) -> Result<Option<Task>, StoreError> {
		Ok(self
			.db
			.prepare_cached(
				"SELECT project, title, agent, state, changed_at, branch FROM tasks
				WHERE id = ?1 AND closed_at IS NOT NULL",
			)?
			.query_row([task.0], |row| {
				Ok(Task {
					id: task,
					project: ProjectId(row.get(0)?),
					title: row.get(1)?,
					agent: from_json(row, 2)?,
					state: from_json(row, 3)?,
					changed_at: time(row.get(4)?),
					branch: row.get(5)?,
				})
			})
			.optional()?)
	}

	/// The closed tasks that had a copy and nobody has brought back since `before`, with the folder of
	/// their project.
	pub(crate) fn closed_places(
		&self,
		before: SystemTime,
	) -> Result<Vec<(TaskId, PathBuf, Kept)>, StoreError> {
		Ok(self
			.db
			.prepare_cached(
				"SELECT tasks.id, projects.path, places.content FROM tasks
				JOIN projects ON projects.id = tasks.project
				JOIN places ON places.task = tasks.id
				WHERE tasks.closed_at < ?1",
			)?
			.query_map([stamp(before)], |row| {
				let path = OsString::from_vec(row.get(1)?).into();
				Ok((TaskId(row.get(0)?), path, from_json(row, 2)?))
			})?
			.collect::<Result<_, _>>()?)
	}

	/// The model each agent worked with the last time, the last agent first.
	pub(crate) fn last_models(&self) -> Result<Vec<Model>, StoreError> {
		let mut models: Vec<Model> = Vec::new();
		let mut query = self.db.prepare_cached(
			"SELECT agent, model FROM tasks JOIN conversations ON task = id
			WHERE model != '' ORDER BY changed_at DESC",
		)?;
		let mut rows = query.query([])?;
		while let Some(row) = rows.next()? {
			let agent: Agent = from_json(row, 0)?;
			if models.iter().all(|known| known.agent != agent) {
				models.push(Model {
					agent,
					name: row.get(1)?,
				});
			}
		}
		Ok(models)
	}
}

/// A task closed before this was kept was closed by the person: nothing else could.
fn closing(stored: Option<String>) -> Closing {
	stored
		.and_then(|stored| serde_json::from_str(&stored).ok())
		.unwrap_or(Closing::ByPerson)
}

#[cfg(test)]
mod tests {
	use std::{path::Path, sync::Arc};

	use super::super::tests::{Open, Temp};
	use super::*;
	use crate::{
		BoardCommand, Command, Need, Settings, Update,
		forge::{self, GitHub},
		project::{Period, Summary, TasksPage, testing::Folder},
	};

	const MERGED: &str = include_str!("../forge/recorded/merged.json");
	const REPOSITORY: &str = include_str!("../forge/recorded/repository.json");

	fn summary(open: &Open, ready: impl Fn(&Summary) -> bool) -> Arc<Summary> {
		open.until(|update| match update {
			Update::Summary(_, summary) if ready(&summary) => Some(summary),
			Update::Failed(failure) => panic!("{failure:?}"),
			_ => None,
		})
	}

	fn tasks_page(open: &Open, ready: impl Fn(&TasksPage) -> bool) -> Arc<TasksPage> {
		open.until(|update| match update {
			Update::TasksPage(_, page) if ready(&page) => Some(page),
			Update::Failed(failure) => panic!("{failure:?}"),
			_ => None,
		})
	}

	fn start(open: &Open, project: ProjectId, title: &str) -> TaskId {
		open.send(Command::NewTask {
			project,
			title: title.into(),
			agent: Agent::Claude,
		});
		let world = open.world(|world| world.tasks().any(|task| task.title == title));
		world.tasks().find(|task| task.title == title).unwrap().id
	}

	#[test]
	fn what_tasks_spend_is_there_the_next_time_also_once_closed() {
		let temp = Temp::new();
		let folder = Folder::repository();
		folder.write("a.txt", "one\ntwo\n");
		folder.commit("start");
		let open = Open::new(&temp.database());
		let project = open.add(folder.path()).projects[0].id;

		open.send(Command::OpenSummary {
			project,
			period: Period::Month,
		});
		let first = summary(&open, |_| true);
		assert!(!first.started);
		// The day of a commit made by this test is the day it runs, but for one at midnight.
		assert_eq!((first.added, first.removed, first.files), (2, 0, 1));

		let (read, left) = (start(&open, project, "read"), start(&open, project, "left"));
		open.run(move |state| {
			state.change_task(read, |task| {
				task.state = TaskState::Waiting(Need::Review { question: false });
			});
			state.record_use(read, 1_000, Duration::from_secs(60));
			state.record_use(read, 500, Duration::from_secs(30));
			state.record_use(left, 200, Duration::from_secs(30));
			state.say(read, "another colour".into());
			state.close(read, Closing::ByPerson);
			state.close(left, Closing::Discarded);
		});
		let wanted = |summary: &Summary| summary.total_tokens() == 1_700 && summary.finished == 1;
		let told = summary(&open, wanted);
		assert_eq!(told.worked, Duration::from_secs(120));
		assert_eq!(told.finished_without_changes, 0);
		assert!(told.by_task[1].discarded && !told.by_task[0].discarded);
		open.close();

		let open = Open::new(&temp.database());
		open.send(Command::OpenSummary {
			project,
			period: Period::Month,
		});
		assert_eq!(summary(&open, |_| true), told);
		open.send(Command::OpenTasks(project));
		let page = tasks_page(&open, |page| !page.closed.is_empty());
		let closed: Vec<_> = page
			.closed
			.iter()
			.map(|task| (task.task, task.how))
			.collect();
		assert_eq!(
			closed,
			[(left, Closing::Discarded), (read, Closing::ByPerson)]
		);

		// Also one that the board no longer shows comes back.
		open.run(|state| state.data.board.closed.clear());
		open.send(Command::Board(BoardCommand::Reopen(left)));
		open.world(|world| world.task(left).is_some());
		tasks_page(&open, |page| page.closed.len() == 1);
	}

	/// A `gh` that knows of one pull request, with the answers in its folder.
	fn gh(folder: &Folder, pull_request: &str) -> GitHub {
		folder.write("pr", pull_request);
		folder.write("repository", REPOSITORY);
		folder.write(
			"found",
			r#"{"data":{"repository":{"pullRequests":{"nodes":[{"number":1,"url":"u",
			"state":"MERGED","headRepositoryOwner":{"login":"cli"}}]}}}}"#,
		);
		folder.write(
			"gh",
			"here=$(dirname \"$0\")\ncase \"$*\" in\n*branch=*) cat \"$here/found\" ;;\n\
			*graphql*) cat \"$here/pr\" ;;\n*) cat \"$here/repository\" ;;\nesac\n",
		);
		GitHub::running(&[Path::new("sh"), &folder.path().join("gh")])
	}

	#[test]
	fn a_task_merged_days_ago_closes_by_itself_but_once() {
		let temp = Temp::new();
		let (folder, answers) = (Folder::repository(), Folder::new());
		folder.git(&["remote", "add", "origin", "https://github.com/cli/cli.git"]);
		let merged = MERGED.replace("2026-12-30T14:55:24Z", "2026-11-02T10:00:00Z");
		let github = gh(&answers, &merged);

		let open = Open::new(&temp.database());
		let project = open.add(folder.path()).projects[0].id;
		let task = start(&open, project, "sent");
		open.run(move |state| {
			state.pages.use_github(github);
			state.change_task(task, |task| {
				task.state = TaskState::Sent;
				task.branch = Some("a-branch".into());
			});
		});
		let after = |close_after_days| {
			Command::SetSettings(Settings {
				close_after_days,
				..Settings::default()
			})
		};
		open.send(after(10_000));
		open.send(Command::OpenTasks(project));
		let page = tasks_page(&open, |page| !page.pull_requests.is_empty());
		assert!(page.closed.is_empty());

		// Fewer days count at once.
		open.send(after(3));
		let page = tasks_page(&open, |page| !page.closed.is_empty());
		assert_eq!(page.closed[0].how, Closing::ByItself);

		open.send(Command::UndoClose);
		open.send(Command::CheckFolders);
		let page = tasks_page(&open, |page| page.closed.is_empty());
		assert_eq!(page.no_forge, None);
		// Anything that was going to close it has been done before this is.
		open.run(move |state| state.change_task(task, |task| task.title = "kept".into()));
		let world = open.world(|world| world.tasks().all(|task| task.title == "kept"));
		assert_eq!(world.task(task).unwrap().state, TaskState::Done);
	}

	#[test]
	fn a_project_out_of_github_says_why_and_the_rest_is_there() {
		let temp = Temp::new();
		let folder = Folder::repository();
		folder.git(&["remote", "add", "origin", "https://example.org/a/b.git"]);
		let open = Open::new(&temp.database());
		let project = open.add(folder.path()).projects[0].id;
		let task = start(&open, project, "sent");
		open.run(move |state| {
			state.change_task(task, |task| {
				task.state = TaskState::Sent;
				task.branch = Some("a-branch".into());
			});
		});
		open.send(Command::OpenTasks(project));
		let page = tasks_page(&open, |page| page.no_forge.is_some());
		assert_eq!(
			page.no_forge,
			Some(forge::Error::NotGitHub {
				host: "example.org".into()
			})
		);
	}
}
