//! What goes in and out of the tables.

use std::{
	collections::{HashMap, HashSet},
	ffi::OsString,
	os::unix::ffi::{OsStrExt, OsStringExt},
	path::PathBuf,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};
use serde::{Serialize, de::DeserializeOwned};

use super::{Ids, Settings, StoreError, spending::forget_spending};
use crate::{
	Bot, BotId, Conversation, Entry, Project, ProjectId, Step, Task, TaskId, World, desk::Kept,
	usage::Spender,
};

pub(super) fn to_json(value: &impl Serialize) -> String {
	serde_json::to_string(value)
		.expect("what the engine holds has no map with other than text keys")
}

pub(super) fn from_json<T: DeserializeOwned>(row: &Row, column: usize) -> rusqlite::Result<T> {
	let text: String = row.get(column)?;
	serde_json::from_str(&text).map_err(|error| {
		rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
	})
}

/// Since 1970, in nanoseconds, so what is read back is equal to what was written.
pub(crate) fn stamp(time: SystemTime) -> i64 {
	time.duration_since(UNIX_EPOCH).map_or(0, |since| {
		i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
	})
}

pub(crate) fn time(stamp: i64) -> SystemTime {
	UNIX_EPOCH + Duration::from_nanos(stamp.max(0) as u64)
}

pub(super) fn world(db: &Connection) -> Result<World, StoreError> {
	let mut tasks: HashMap<ProjectId, Vec<Arc<Task>>> = HashMap::new();
	let mut query = db.prepare(
		"SELECT id, project, title, agent, state, changed_at, branch FROM tasks
		WHERE closed_at IS NULL ORDER BY position, id",
	)?;
	let mut rows = query.query([])?;
	while let Some(row) = rows.next()? {
		let project = ProjectId(row.get(1)?);
		tasks.entry(project).or_default().push(Arc::new(Task {
			id: TaskId(row.get(0)?),
			project,
			title: row.get(2)?,
			agent: from_json(row, 3)?,
			state: from_json(row, 4)?,
			changed_at: time(row.get(5)?),
			branch: row.get(6)?,
		}));
	}

	let (mut projects, mut removed) = (Vec::new(), None);
	let mut query = db.prepare(
		"SELECT id, name, path, look, origin, removed FROM projects ORDER BY position, id",
	)?;
	let mut rows = query.query([])?;
	while let Some(row) = rows.next()? {
		let id = ProjectId(row.get(0)?);
		let project = Arc::new(Project {
			id,
			name: row.get(1)?,
			path: PathBuf::from(OsString::from_vec(row.get(2)?)),
			look: from_json(row, 3)?,
			origin: from_json(row, 4)?,
			missing: false,
			git: false,
			tasks: tasks.remove(&id).unwrap_or_default(),
		});
		if row.get(5)? {
			removed = Some(project);
		} else {
			projects.push(project);
		}
	}

	let bots = db
		.prepare(
			"SELECT id, name, purpose, shape, color, state, last, changed_at, pinned FROM bots
			ORDER BY position, id",
		)?
		.query_map([], |row| {
			Ok(Arc::new(Bot {
				id: BotId(row.get(0)?),
				name: row.get(1)?,
				purpose: row.get(2)?,
				shape: from_json(row, 3)?,
				color: row.get(4)?,
				state: from_json(row, 5)?,
				last: row.get(6)?,
				changed_at: time(row.get(7)?),
				pinned: row.get(8)?,
			}))
		})?
		.collect::<Result<_, _>>()?;

	Ok(World {
		projects,
		bots,
		removed,
	})
}

/// The highest ids ever given, counting what has since been removed.
pub(super) fn last_ids(db: &Connection) -> Result<Ids, StoreError> {
	let last = |table| -> rusqlite::Result<i64> {
		let found = db
			.query_row(
				"SELECT seq FROM sqlite_sequence WHERE name = ?1",
				[table],
				|row| row.get(0),
			)
			.optional()?;
		Ok(found.unwrap_or(0))
	};
	Ok(Ids {
		project: last("projects")?,
		task: last("tasks")?,
	})
}

/// Every project, and whether it is the one that was removed and can still come back.
fn every(world: &World) -> impl Iterator<Item = (&Arc<Project>, bool)> {
	let removed = world.removed.iter().map(|project| (project, true));
	(world.projects.iter().map(|project| (project, false))).chain(removed)
}

/// Writes what differs between `old`, which is what the tables hold, and `new`.
pub(super) fn save_world(db: &Connection, old: &World, new: &World) -> Result<(), StoreError> {
	let kept: HashSet<ProjectId> = every(new).map(|(project, _)| project.id).collect();
	let open: HashSet<TaskId> = every(new)
		.flat_map(|(project, _)| &project.tasks)
		.map(|task| task.id)
		.collect();

	// Removals go first: a folder that was removed may be coming back as another project.
	for (project, _) in every(old) {
		if !kept.contains(&project.id) {
			db.execute("DELETE FROM projects WHERE id = ?1", [project.id.0])?;
			forget_spending(db, Spender::Project(project.id))?;
		}
	}
	for task in every(old).flat_map(|(project, _)| &project.tasks) {
		if !open.contains(&task.id) {
			db.execute(
				"UPDATE tasks SET closed_at = ?2 WHERE id = ?1",
				params![task.id.0, stamp(SystemTime::now())],
			)?;
		}
	}

	let old_projects: HashMap<ProjectId, (usize, bool, &Arc<Project>)> = every(old)
		.enumerate()
		.map(|(position, (project, removed))| (project.id, (position, removed, project)))
		.collect();
	let old_tasks: HashMap<TaskId, (usize, &Arc<Task>)> = every(old)
		.flat_map(|(project, _)| project.tasks.iter().enumerate())
		.map(|(position, task)| (task.id, (position, task)))
		.collect();

	for (position, (project, removed)) in every(new).enumerate() {
		let before = old_projects.get(&project.id);
		if before.is_some_and(|(at, was_removed, known)| {
			(*at, *was_removed) == (position, removed) && Arc::ptr_eq(known, project)
		}) {
			continue;
		}
		db.prepare_cached(
			"INSERT INTO projects (id, path, name, look, origin, position, removed)
			VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
			ON CONFLICT (id) DO UPDATE SET path = ?2, name = ?3, look = ?4, origin = ?5,
				position = ?6, removed = ?7",
		)?
		.execute(params![
			project.id.0,
			project.path.as_os_str().as_bytes(),
			project.name,
			to_json(&project.look),
			to_json(&project.origin),
			position as i64,
			removed,
		])?;
		for (position, task) in project.tasks.iter().enumerate() {
			let before = old_tasks.get(&task.id);
			if before.is_some_and(|(at, known)| *at == position && Arc::ptr_eq(known, task)) {
				continue;
			}
			// Only the columns of a `Task`: the rest belong to other parts.
			db.prepare_cached(
				"INSERT INTO tasks (id, project, title, agent, state, changed_at, branch, position)
				VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
				ON CONFLICT (id) DO UPDATE SET project = ?2, title = ?3, agent = ?4, state = ?5,
					changed_at = ?6, branch = ?7, position = ?8, closed_at = NULL",
			)?
			.execute(params![
				task.id.0,
				project.id.0,
				task.title,
				to_json(&task.agent),
				to_json(&task.state),
				stamp(task.changed_at),
				task.branch,
				position as i64,
			])?;
		}
	}

	if old.bots != new.bots {
		let kept: HashSet<BotId> = new.bots.iter().map(|bot| bot.id).collect();
		for bot in &old.bots {
			if !kept.contains(&bot.id) {
				db.execute("DELETE FROM bots WHERE id = ?1", [bot.id.0])?;
				forget_spending(db, Spender::Bot(bot.id))?;
			}
		}
		for (position, bot) in new.bots.iter().enumerate() {
			db.prepare_cached(
				"INSERT OR REPLACE INTO bots
					(id, name, purpose, shape, color, state, last, changed_at, pinned, position)
				VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
			)?
			.execute(params![
				bot.id.0,
				bot.name,
				bot.purpose,
				to_json(&bot.shape),
				bot.color,
				to_json(&bot.state),
				bot.last,
				stamp(bot.changed_at),
				bot.pinned,
				position as i64,
			])?;
		}
	}
	Ok(())
}

pub(super) fn task_exists(db: &Connection, task: TaskId) -> Result<bool, StoreError> {
	Ok(db
		.prepare_cached("SELECT 1 FROM tasks WHERE id = ?1")?
		.exists([task.0])?)
}

pub(super) fn place(db: &Connection, task: TaskId) -> Result<Kept, StoreError> {
	let kept = db
		.prepare_cached("SELECT content FROM places WHERE task = ?1")?
		.query_row([task.0], |row| from_json(row, 0))
		.optional()?;
	let mut kept: Kept = kept.unwrap_or_default();
	kept.renew(|| conversation(db, task))?;
	Ok(kept)
}

pub(super) fn save_place(db: &Connection, task: TaskId, kept: &Kept) -> Result<(), StoreError> {
	db.prepare_cached(
		"INSERT INTO places (task, content) VALUES (?1, ?2)
			ON CONFLICT (task) DO UPDATE SET content = excluded.content",
	)?
	.execute(params![task.0, to_json(kept)])?;
	Ok(())
}

/// What is stored of a task's conversation, which is empty if nothing was ever said.
pub(super) fn conversation(db: &Connection, task: TaskId) -> Result<Conversation, StoreError> {
	let mut conversation = db
		.query_row(
			"SELECT model, context, ready FROM conversations WHERE task = ?1",
			[task.0],
			|row| {
				Ok(Conversation {
					entries: Vec::new(),
					model: row.get(0)?,
					context: from_json(row, 1)?,
					ready: from_json(row, 2)?,
				})
			},
		)
		.optional()?
		.unwrap_or_default();
	conversation.entries = db
		.prepare_cached("SELECT content FROM entries WHERE task = ?1 ORDER BY position")?
		.query_map([task.0], |row| {
			from_json(row, 0).map(|entry| Arc::new(as_left(entry)))
		})?
		.collect::<Result<_, _>>()?;
	Ok(conversation)
}

/// All that is kept of the conversations and the facts of the tasks that names a preview.
pub(super) fn naming_previews(db: &Connection) -> Result<String, StoreError> {
	let mut statement = db.prepare(
		"SELECT content FROM entries WHERE instr(content, 'previews') > 0
		UNION ALL SELECT content FROM facts WHERE instr(content, 'previews') > 0",
	)?;
	let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
	Ok(rows.collect::<Result<_, _>>()?)
}

/// Nothing is being done in what was left another day.
fn as_left(mut entry: Entry) -> Entry {
	if let Entry::Work(work) = &mut entry {
		work.ended = true;
		for step in &mut work.steps {
			if let Step::Writing { path, .. } = step {
				*step = Step::Other {
					title: std::mem::take(path),
					outcome: None,
					seconds: 0.,
				};
			}
		}
	}
	entry
}

/// Writes the entries that are not the same as in `old`, so one more message is one more row.
pub(super) fn save_conversation(
	db: &Connection,
	task: TaskId,
	old: Option<&Conversation>,
	new: &Conversation,
) -> Result<(), StoreError> {
	let same_rest = old.is_some_and(|old| {
		old.model == new.model && old.context == new.context && old.ready == new.ready
	});
	if !same_rest {
		db.prepare_cached(
			"INSERT OR REPLACE INTO conversations (task, model, context, ready)
			VALUES (?1, ?2, ?3, ?4)",
		)?
		.execute(params![
			task.0,
			new.model,
			to_json(&new.context),
			to_json(&new.ready),
		])?;
	}
	let before = old.map_or(&[][..], |old| &old.entries);
	for (position, entry) in new.entries.iter().enumerate() {
		if before
			.get(position)
			.is_some_and(|known| Arc::ptr_eq(known, entry))
		{
			continue;
		}
		db.prepare_cached(
			"INSERT OR REPLACE INTO entries (task, position, content) VALUES (?1, ?2, ?3)",
		)?
		.execute(params![task.0, position as i64, to_json(&**entry)])?;
	}
	if new.entries.len() < before.len() {
		db.execute(
			"DELETE FROM entries WHERE task = ?1 AND position >= ?2",
			params![task.0, new.entries.len() as i64],
		)?;
	}
	Ok(())
}

pub(super) fn marks(db: &Connection, task: TaskId) -> Result<HashMap<String, i64>, StoreError> {
	Ok(db
		.prepare_cached("SELECT path, hash FROM read_files WHERE task = ?1")?
		.query_map([task.0], |row| Ok((row.get(0)?, row.get(1)?)))?
		.collect::<Result<_, _>>()?)
}

/// Keeps or forgets that a file was read as it is now.
pub(super) fn save_mark(
	db: &Connection,
	task: TaskId,
	path: &str,
	version: Option<i64>,
) -> Result<(), StoreError> {
	match version {
		Some(version) => db.execute(
			"INSERT OR REPLACE INTO read_files (task, path, hash)
			SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM tasks WHERE id = ?1)",
			params![task.0, path, version],
		)?,
		None => db.execute(
			"DELETE FROM read_files WHERE task = ?1 AND path = ?2",
			params![task.0, path],
		)?,
	};
	Ok(())
}

/// Each field apart: one this version can't read takes its default and leaves the others.
pub(super) fn settings(db: &Connection) -> Result<Settings, StoreError> {
	let mut settings = Settings::default();
	let mut query = db.prepare("SELECT key, value FROM settings")?;
	let mut rows = query.query([])?;
	while let Some(row) = rows.next()? {
		let key: String = row.get(0)?;
		let Ok(value) = serde_json::from_str(&row.get::<_, String>(1)?) else {
			continue;
		};
		let mut fields = serde_json::to_value(&settings).expect("settings are plain data");
		fields[key] = value;
		if let Ok(with_field) = serde_json::from_value(fields) {
			settings = with_field;
		}
	}
	Ok(settings)
}

pub(super) fn save_settings(db: &Connection, settings: &Settings) -> Result<(), StoreError> {
	let fields = serde_json::to_value(settings).expect("settings are plain data");
	let transaction = db.unchecked_transaction()?;
	for (key, value) in fields.as_object().into_iter().flatten() {
		transaction.execute(
			"INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
			params![key, value.to_string()],
		)?;
	}
	transaction.commit()?;
	Ok(())
}
