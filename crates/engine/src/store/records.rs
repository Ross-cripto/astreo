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

use super::{Ids, Settings, StoreError, settings::change, spending::forget_spending};
use crate::{
	Agent, Bot, BotId, BotShape, BotState, Context, Conversation, Entry, Look, Origin, Project,
	ProjectId, Step, Task, TaskId, TaskState, World, desk::Kept, usage::Spender,
};

pub(super) fn to_json(value: &impl Serialize) -> String {
	serde_json::to_string(value)
		.expect("what the engine holds has no map with other than text keys")
}

pub(crate) fn from_json<T: DeserializeOwned>(row: &Row, column: usize) -> rusqlite::Result<T> {
	let text: String = row.get(column)?;
	serde_json::from_str(&text).map_err(|error| {
		rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
	})
}

/// What can't be read of a table stays there as it is, with the first reason in `unread`, and the rest
/// is read. This is for what has to have something in its place.
fn or<T: DeserializeOwned>(
	row: &Row,
	column: usize,
	instead: T,
	unread: &mut Option<StoreError>,
) -> T {
	from_json(row, column).unwrap_or_else(|error| {
		unread.get_or_insert(error.into());
		instead
	})
}

/// The same for the rows of a list, which goes on without the ones that can't be read.
pub(crate) fn readable<T>(
	rows: impl Iterator<Item = rusqlite::Result<T>>,
	unread: &mut Option<StoreError>,
) -> Result<Vec<T>, StoreError> {
	let mut all = Vec::new();
	for row in rows {
		match row {
			Ok(row) => all.push(row),
			Err(error @ rusqlite::Error::FromSqlConversionFailure(..)) => {
				unread.get_or_insert(error.into());
			}
			Err(error) => return Err(error.into()),
		}
	}
	Ok(all)
}

/// What to write of something that may be there and not be readable: nothing when it is the same.
fn new_json<T: Serialize + PartialEq>(old: Option<&T>, new: &T) -> Option<String> {
	(old != Some(new)).then(|| to_json(new))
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

pub(super) fn world(db: &Connection, unread: &mut Option<StoreError>) -> Result<World, StoreError> {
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
			agent: or(row, 3, Agent::Claude, unread),
			state: or(row, 4, TaskState::Paused, unread),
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
			look: or(row, 3, Look::ALL[0], unread),
			// The one whose code is let do the least.
			origin: or(row, 4, Origin::Others, unread),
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
				shape: or(row, 3, BotShape::Ball, unread),
				color: row.get(4)?,
				state: or(row, 5, BotState::Calm, unread),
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

	// Two projects can have changed folders, and no two can be in the same one on the way.
	for (project, _) in every(new) {
		let before = old_projects.get(&project.id);
		if before.is_some_and(|(.., known)| known.path != project.path) {
			db.execute(
				"UPDATE projects SET path = CAST(x'00' || id AS BLOB) WHERE id = ?1",
				[project.id.0],
			)?;
		}
	}
	for (position, (project, removed)) in every(new).enumerate() {
		let before = old_projects.get(&project.id);
		if before.is_some_and(|(at, was_removed, known)| {
			(*at, *was_removed) == (position, removed) && Arc::ptr_eq(known, project)
		}) {
			continue;
		}
		db.prepare_cached(
			"INSERT INTO projects (id, path, name, look, origin, position, removed)
			VALUES (?1, ?2, ?3, coalesce(?4, (SELECT look FROM projects WHERE id = ?1)),
				coalesce(?5, (SELECT origin FROM projects WHERE id = ?1)), ?6, ?7)
			ON CONFLICT (id) DO UPDATE SET path = excluded.path, name = excluded.name,
				look = excluded.look, origin = excluded.origin, position = excluded.position,
				removed = excluded.removed",
		)?
		.execute(params![
			project.id.0,
			project.path.as_os_str().as_bytes(),
			project.name,
			new_json(before.map(|(.., known)| &known.look), &project.look),
			new_json(before.map(|(.., known)| &known.origin), &project.origin),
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
				VALUES (?1, ?2, ?3, coalesce(?4, (SELECT agent FROM tasks WHERE id = ?1)),
					coalesce(?5, (SELECT state FROM tasks WHERE id = ?1)), ?6, ?7, ?8)
				ON CONFLICT (id) DO UPDATE SET project = excluded.project, title = excluded.title,
					agent = excluded.agent, state = excluded.state, changed_at = excluded.changed_at,
					branch = excluded.branch, position = excluded.position, closed_at = NULL",
			)?
			.execute(params![
				task.id.0,
				project.id.0,
				task.title,
				new_json(before.map(|(_, known)| &known.agent), &task.agent),
				new_json(before.map(|(_, known)| &known.state), &task.state),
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
			let before = old.bots.iter().find(|known| known.id == bot.id);
			db.prepare_cached(
				"INSERT OR REPLACE INTO bots
					(id, name, purpose, shape, color, state, last, changed_at, pinned, position)
				VALUES (?1, ?2, ?3, coalesce(?4, (SELECT shape FROM bots WHERE id = ?1)), ?5,
					coalesce(?6, (SELECT state FROM bots WHERE id = ?1)), ?7, ?8, ?9, ?10)",
			)?
			.execute(params![
				bot.id.0,
				bot.name,
				bot.purpose,
				new_json(before.map(|known| &known.shape), &bot.shape),
				bot.color,
				new_json(before.map(|known| &known.state), &bot.state),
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
	// What can't be read of the conversation is told when it is opened.
	kept.renew(|| conversation(db, task, &mut None))?;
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
pub(super) fn conversation(
	db: &Connection,
	task: TaskId,
	unread: &mut Option<StoreError>,
) -> Result<Conversation, StoreError> {
	let mut conversation = db
		.query_row(
			"SELECT model, context, ready FROM conversations WHERE task = ?1",
			[task.0],
			|row| {
				Ok(Conversation {
					entries: Vec::new(),
					model: row.get(0)?,
					context: or(row, 1, Context::default(), unread),
					ready: or(row, 2, None, unread),
				})
			},
		)
		.optional()?
		.unwrap_or_default();
	conversation.entries = db
		.prepare_cached("SELECT content FROM entries WHERE task = ?1 ORDER BY position")?
		.query_map([task.0], |row| {
			// Each one is at its place in the list, so the place is kept.
			let nothing = Entry::Agent {
				text: String::new(),
			};
			Ok(Arc::new(as_left(or(row, 0, nothing, unread))))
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

/// Each field apart, and the ones of other parts are not looked at.
pub(super) fn settings(
	db: &Connection,
	unread: &mut Option<StoreError>,
) -> Result<Settings, StoreError> {
	let mut settings = Settings::default();
	let mut query = db.prepare("SELECT key, value FROM settings")?;
	let mut rows = query.query([])?;
	while let Some(row) = rows.next()? {
		if let Err(error) = settings.take(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?) {
			unread.get_or_insert(StoreError::Unread {
				detail: error.to_string(),
			});
		}
	}
	Ok(settings)
}

/// Writes what differs from `old`, over what the table has: there may be more there than could be read.
pub(super) fn save_settings(
	db: &Connection,
	old: &Settings,
	new: &Settings,
) -> Result<(), StoreError> {
	let fields = |settings| serde_json::to_value(settings).expect("settings are plain data");
	let (old, new) = (fields(old), fields(new));
	for (key, to) in new.as_object().into_iter().flatten() {
		let was = &old[key];
		if was == to {
			continue;
		}
		let stored = db
			.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
				Ok(from_json(row, 0).ok())
			})
			.optional()?;
		let value = change(
			stored.flatten().unwrap_or_else(|| was.clone()),
			was,
			to.clone(),
		);
		db.execute(
			"INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
			params![key, value.to_string()],
		)?;
	}
	Ok(())
}
