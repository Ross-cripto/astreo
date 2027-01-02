//! What Astreo knows, kept in one SQLite file.
//!
//! Nothing has to ask for its work to be saved: after each message the engine's thread handles,
//! what is no longer the same `Arc` as the last time is written again.

mod held;
mod models;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "linux.rs")]
mod place;
mod projects;
mod proof;
mod records;
mod schema;
mod settings;
mod spending;
mod state;
#[cfg(test)]
mod tests;
mod usage;
mod visits;

use std::{
	collections::{HashMap, HashSet},
	fs::{self, File, OpenOptions, TryLockError},
	io,
	os::unix::fs::{DirBuilderExt, OpenOptionsExt},
	path::{Path, PathBuf},
	sync::Arc,
	time::Duration,
};

use rusqlite::{Connection, ErrorCode, config::DbConfig};
use serde::{Deserialize, Serialize};

pub(crate) use projects::Ids;
pub use projects::ProjectFailure;
pub(crate) use proof::Seen;
pub(crate) use records::{from_json, readable, stamp, time};
pub use settings::{Appearance, Language, Motion, Opens, Settings};

use crate::{Changes, Conversation, Data, Note, TaskId, Ticks, World};

/// Why what Astreo knows could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoreError {
	/// A newer Astreo wrote the database. It was left as it was.
	Newer { found: u32, known: u32 },
	/// Another Astreo has it open.
	InUse,
	/// It is not a database, or not a whole one.
	Damaged { detail: String },
	/// Something in it can't be read. It was left as it was, and the rest goes on.
	Unread { detail: String },
	/// There is no room on the disk.
	Full,
	/// The system does not let Astreo read or write there.
	Denied { detail: String },
	/// `detail` is what the system said, for a log.
	Other { detail: String },
}

impl From<rusqlite::Error> for StoreError {
	fn from(error: rusqlite::Error) -> Self {
		let detail = error.to_string();
		if matches!(
			error,
			rusqlite::Error::FromSqlConversionFailure(..)
				| rusqlite::Error::InvalidColumnType(..)
				| rusqlite::Error::IntegralValueOutOfRange(..)
		) {
			return Self::Unread { detail };
		}
		match error.sqlite_error_code() {
			Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::InUse,
			Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Self::Damaged { detail },
			Some(ErrorCode::DiskFull) => Self::Full,
			Some(ErrorCode::ReadOnly | ErrorCode::PermissionDenied | ErrorCode::CannotOpen) => {
				Self::Denied { detail }
			}
			_ => Self::Other { detail },
		}
	}
}

impl From<io::Error> for StoreError {
	fn from(error: io::Error) -> Self {
		let detail = error.to_string();
		match error.kind() {
			io::ErrorKind::StorageFull => Self::Full,
			io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
				Self::Denied { detail }
			}
			_ => Self::Other { detail },
		}
	}
}

/// Where the database of this person is, or `None` when the system does not say where home is.
pub fn default_database() -> Option<PathBuf> {
	place::data_folder(|name| std::env::var_os(name)).map(|folder| folder.join("astreo.db"))
}

/// The open database and what it is known to hold.
pub(crate) struct Store {
	folder: PathBuf,
	db: Connection,
	saved: Saved,
	/// Conversations that could not be read, which nothing may write over.
	unreadable: HashSet<TaskId>,
	/// Why something of what it opened with could not be read, until it is told.
	unread: Option<StoreError>,
	/// The last save failed and the window was told.
	failing: bool,
	/// The last field, so the database is closed before another Astreo can open it.
	_lock: Lock,
}

/// Held while the store lives; the system lets it go if the process dies.
struct Lock(File);

impl Drop for Lock {
	/// Closing the file is not enough: a program being started at that moment still has a copy of it.
	fn drop(&mut self) {
		self.0.unlock().ok();
	}
}

/// What was last written. Holding these `Arc`s makes any change to the state a new one.
#[derive(Default)]
struct Saved {
	settings: Settings,
	world: World,
	conversations: HashMap<TaskId, Arc<Conversation>>,
	changes: HashMap<TaskId, Arc<Changes>>,
	notes: HashMap<TaskId, Vec<Arc<Note>>>,
}

impl Store {
	/// The notes of a task as they are in the tables.
	pub(crate) fn has_notes(&mut self, task: TaskId, notes: Vec<Arc<Note>>) {
		self.saved.notes.insert(task, notes);
	}

	/// For the parts that keep tables of their own, added as migrations in `schema.rs`.
	pub(crate) fn db(&self) -> &Connection {
		&self.db
	}

	/// All that is kept that can name a preview.
	pub(crate) fn naming_previews(&self) -> Result<String, StoreError> {
		records::naming_previews(&self.db)
	}

	/// Whether the tables have a task. One made by this very message is not there yet.
	pub(crate) fn has_task(&self, task: TaskId) -> bool {
		records::task_exists(&self.db, task).unwrap_or(false)
	}

	/// Which version of each file of a task the person has read.
	pub(crate) fn ticks(&self, task: TaskId) -> Result<Ticks, StoreError> {
		let marks = records::marks(&self.db, task)?;
		Ok(marks
			.into_iter()
			.map(|(path, version)| (path, version as u64))
			.collect())
	}

	/// Where this person's data is, for what is kept as a file of its own.
	pub(crate) fn folder(&self) -> &Path {
		&self.folder
	}

	pub(crate) fn open(path: &Path) -> Result<(Self, Data, Settings, Ids), StoreError> {
		// The conversations and the paths in there are nobody else's business.
		if let Some(folder) = path
			.parent()
			.filter(|folder| !folder.as_os_str().is_empty())
		{
			fs::DirBuilder::new()
				.recursive(true)
				.mode(0o700)
				.create(folder)?;
		}
		let mut lock = path.as_os_str().to_owned();
		lock.push(".lock");
		let lock = private_file(Path::new(&lock))?;
		match lock.try_lock() {
			Ok(()) => {}
			Err(TryLockError::WouldBlock) => return Err(StoreError::InUse),
			Err(TryLockError::Error(error)) => return Err(error.into()),
		}
		let lock = Lock(lock);
		// SQLite gives its other files the permissions of this one.
		private_file(path)?;

		let mut db = Connection::open(path)?;
		db.busy_timeout(Duration::from_secs(2))?;
		let known = schema::MIGRATIONS.len() as u32;
		let found = schema::version(&db)?;
		if found > known {
			db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
			return Err(StoreError::Newer { found, known });
		}
		db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
		db.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;")?;
		if found > 0 && found < known {
			keep_before(&db, path)?;
		}
		schema::migrate(&mut db, schema::MIGRATIONS)?;

		let mut unread = None;
		let world = records::world(&db, &mut unread)?;
		let settings = records::settings(&db, &mut unread)?;
		let ids = records::last_ids(&db)?;
		let store = Self {
			folder: path.parent().map(Path::to_path_buf).unwrap_or_default(),
			db,
			saved: Saved {
				settings: settings.clone(),
				world: world.clone(),
				..Saved::default()
			},
			unreadable: HashSet::new(),
			unread,
			failing: false,
			_lock: lock,
		};
		let data = Data {
			world,
			..Data::default()
		};
		Ok((store, data, settings, ids))
	}
}

/// Leaves a copy of the database at its side, in place of the one of the last time, before its tables
/// change.
fn keep_before(db: &Connection, path: &Path) -> Result<(), StoreError> {
	// What is still in the other file of SQLite goes to this one.
	let is_busy = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
	if is_busy {
		return Err(StoreError::InUse);
	}
	let [half, before] = [".half", ".before"].map(|end| {
		let mut name = path.as_os_str().to_owned();
		name.push(end);
		PathBuf::from(name)
	});
	fs::copy(path, &half)?;
	fs::rename(half, before)?;
	Ok(())
}

fn private_file(path: &Path) -> io::Result<File> {
	OpenOptions::new()
		.read(true)
		.write(true)
		.create(true)
		.truncate(false)
		.mode(0o600)
		.open(path)
}
