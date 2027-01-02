use rusqlite::{Connection, TransactionBehavior};

use super::StoreError;

/// Applied in order, and each exactly once. One that was released is never edited: add another.
pub(super) const MIGRATIONS: &[&str] = &[
	// Ids are AUTOINCREMENT so that of a removed project or task is never given to another: other
	// things, such as folders on disk, are named after them.
	"CREATE TABLE projects (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		path BLOB NOT NULL UNIQUE,
		name TEXT NOT NULL,
		look TEXT NOT NULL,
		origin TEXT NOT NULL,
		position INTEGER NOT NULL
	);
	CREATE TABLE tasks (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		project INTEGER NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
		title TEXT NOT NULL,
		agent TEXT NOT NULL,
		state TEXT NOT NULL,
		changed_at INTEGER NOT NULL,
		branch TEXT,
		copy_path BLOB,
		base_commit TEXT,
		closed_at INTEGER,
		position INTEGER NOT NULL
	);
	CREATE INDEX tasks_of_project ON tasks (project);
	CREATE TABLE conversations (
		task INTEGER PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
		model TEXT NOT NULL,
		context TEXT NOT NULL,
		ready TEXT NOT NULL
	);
	CREATE TABLE entries (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		position INTEGER NOT NULL,
		content TEXT NOT NULL,
		PRIMARY KEY (task, position)
	) WITHOUT ROWID;
	CREATE TABLE bots (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		name TEXT NOT NULL,
		purpose TEXT NOT NULL,
		shape TEXT NOT NULL,
		color INTEGER NOT NULL,
		state TEXT NOT NULL,
		last TEXT NOT NULL,
		changed_at INTEGER NOT NULL,
		pinned INTEGER NOT NULL,
		position INTEGER NOT NULL
	);
	CREATE TABLE read_files (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		path TEXT NOT NULL,
		hash INTEGER NOT NULL,
		PRIMARY KEY (task, path)
	) WITHOUT ROWID;
	CREATE TABLE settings (
		key TEXT PRIMARY KEY,
		value TEXT NOT NULL
	) WITHOUT ROWID;",
	// The agents the person uses, and the tools whose agents may be read.
	"CREATE TABLE specialists (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		data TEXT NOT NULL
	);
	CREATE TABLE agent_sources (
		tool TEXT PRIMARY KEY
	) WITHOUT ROWID;",
	"CREATE TABLE places (
		task INTEGER PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);",
	"CREATE TABLE side_by_side (id INTEGER PRIMARY KEY CHECK (id = 0), value TEXT NOT NULL);",
	// What each task spent, day by day, and how it ended.
	"CREATE TABLE task_use (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		day TEXT NOT NULL,
		tokens INTEGER NOT NULL,
		worked INTEGER NOT NULL,
		PRIMARY KEY (task, day)
	) WITHOUT ROWID;
	ALTER TABLE tasks ADD COLUMN closed_how TEXT;
	ALTER TABLE tasks ADD COLUMN asked_changes INTEGER NOT NULL DEFAULT 0;
	ALTER TABLE tasks ADD COLUMN added INTEGER;
	ALTER TABLE tasks ADD COLUMN removed INTEGER;",
	"CREATE TABLE pulls (task INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE, record TEXT NOT NULL);",
	// Without a project it holds in all of them. Without content it was taken out: its row stays so
	// that its id is never given to another.
	"CREATE TABLE guardrails (
		id TEXT PRIMARY KEY NOT NULL,
		project INTEGER REFERENCES projects (id) ON DELETE CASCADE,
		content TEXT
	);
	CREATE INDEX guardrails_of_project ON guardrails (project);",
	// Who already works here does not get the welcome of the first time.
	"INSERT OR IGNORE INTO settings (key, value)
		SELECT 'welcome', '\"done\"' WHERE EXISTS (SELECT 1 FROM projects);",
	// What is being written for a project and is not a task yet.
	"CREATE TABLE drafts (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		text TEXT NOT NULL
	);",
	// The ticks were made over what was shown of a file, and now over all that it has.
	"DELETE FROM read_files;
	CREATE TABLE notes (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		id INTEGER NOT NULL,
		content TEXT NOT NULL,
		PRIMARY KEY (task, id)
	) WITHOUT ROWID;
	CREATE TABLE facts (
		id INTEGER PRIMARY KEY,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);
	CREATE INDEX facts_of_task ON facts (task);
	CREATE TABLE plans (
		task INTEGER PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);
	CREATE TABLE sent (
		id INTEGER PRIMARY KEY,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);
	CREATE INDEX sent_of_task ON sent (task);",
	// A bot's row is replaced each time it changes, so these do not hang from it: the cascade would
	// empty them.
	"CREATE TABLE bot_insides (
		bot INTEGER PRIMARY KEY,
		content TEXT NOT NULL
	);
	CREATE TABLE bot_talk (
		bot INTEGER NOT NULL,
		position INTEGER NOT NULL,
		content TEXT NOT NULL,
		PRIMARY KEY (bot, position)
	) WITHOUT ROWID;
	CREATE TABLE memory (
		id INTEGER PRIMARY KEY CHECK (id = 1),
		content TEXT NOT NULL
	);",
	// What was used lately, by the name the window gives it, in seconds since 1970.
	"CREATE TABLE lately (
		thing TEXT PRIMARY KEY,
		used_at INTEGER NOT NULL
	) WITHOUT ROWID;",
	// How the web of each project starts, when it was chosen.
	"CREATE TABLE webs (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		run TEXT NOT NULL
	);",
	// What is spent by whoever spends, which is not always a task. And what each agent last said of its
	// account.
	"CREATE TABLE spending (
		day TEXT NOT NULL,
		kind TEXT NOT NULL,
		spender INTEGER NOT NULL,
		agent TEXT NOT NULL,
		tokens INTEGER NOT NULL,
		PRIMARY KEY (day, kind, spender, agent)
	) WITHOUT ROWID;
	INSERT INTO spending (day, kind, spender, agent, tokens)
		SELECT day, 'project', project, agent, SUM(tokens) FROM task_use JOIN tasks ON id = task
		GROUP BY day, project, agent HAVING SUM(tokens) > 0;
	CREATE TABLE accounts (
		agent TEXT PRIMARY KEY,
		content TEXT NOT NULL
	) WITHOUT ROWID;",
	// What each key is for. Its value is in the storage of the system and never here. It does not go
	// with its project by itself: first its value has to be deleted.
	"CREATE TABLE keys (
		id TEXT PRIMARY KEY NOT NULL,
		project INTEGER NOT NULL,
		name TEXT NOT NULL,
		hosts TEXT NOT NULL,
		seed BLOB NOT NULL,
		version INTEGER NOT NULL,
		used INTEGER,
		removed INTEGER NOT NULL
	);",
	// What each project asks for besides what holds in all.
	"CREATE TABLE permissions (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);",
	// What was brought into a draft, in the place where it is. Without anything brought, it has none.
	"ALTER TABLE drafts ADD COLUMN parts TEXT;",
	// What the quiet hours hold back, in the order it came.
	"CREATE TABLE held (
		position INTEGER PRIMARY KEY,
		about TEXT NOT NULL
	);",
	// The models each agent had the last time it worked.
	"CREATE TABLE agent_models (agent TEXT PRIMARY KEY, models TEXT NOT NULL);",
	// The conversation where the harness of each project is made.
	"CREATE TABLE harness_talk (
		project INTEGER PRIMARY KEY,
		content TEXT NOT NULL
	);",
	// What is known of the projects of others: which one it is there and where what is sent goes.
	"CREATE TABLE others (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		record TEXT NOT NULL
	);",
	// The devices that can come in, by their key. What each proves to have before it is answered is a
	// secret of it and of this computer.
	"CREATE TABLE devices (
		id INTEGER PRIMARY KEY AUTOINCREMENT,
		name TEXT NOT NULL,
		print BLOB NOT NULL UNIQUE,
		knock BLOB NOT NULL,
		since INTEGER NOT NULL,
		seen INTEGER NOT NULL,
		agents TEXT NOT NULL
	);",
	// What the card of each closed task says.
	"CREATE TABLE closed_cards (
		task INTEGER PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
		card TEXT NOT NULL
	);",
	// What a new project can begin with, until its first task.
	"CREATE TABLE first_steps (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		steps TEXT NOT NULL
	);",
	// When each agent looked at each task, and what it found there. How an agent looks is with what it
	// found, which stays when the agent goes.
	"CREATE TABLE visits (
		id INTEGER PRIMARY KEY,
		agent INTEGER NOT NULL REFERENCES specialists (id) ON DELETE CASCADE,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		at INTEGER NOT NULL
	);
	CREATE INDEX visits_of_task ON visits (task);
	CREATE INDEX visits_of_agent ON visits (agent, task);
	CREATE TABLE findings (
		id INTEGER PRIMARY KEY,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		face TEXT NOT NULL,
		text TEXT NOT NULL,
		fixed INTEGER NOT NULL,
		at INTEGER NOT NULL
	);
	CREATE INDEX findings_of_task ON findings (task);",
	// The commits that are of each task. Without a stamp git here does not have it yet.
	"CREATE TABLE task_commits (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		commit_id TEXT NOT NULL,
		stamp TEXT,
		merged INTEGER NOT NULL,
		PRIMARY KEY (task, commit_id)
	) WITHOUT ROWID;",
	// What is proved of an agent: what it saw and said each time, and what got away from it. An agent of
	// the market that is only tried has no row of its own, and the ones that the person does not want
	// to hear of are not recommended again.
	"ALTER TABLE visits ADD COLUMN glance TEXT;
	CREATE TABLE trials (
		listing TEXT NOT NULL,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		glance TEXT NOT NULL,
		at INTEGER NOT NULL,
		PRIMARY KEY (listing, task)
	) WITHOUT ROWID;
	CREATE TABLE escapes (
		agent INTEGER NOT NULL REFERENCES specialists (id) ON DELETE CASCADE,
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		what TEXT NOT NULL,
		proof TEXT NOT NULL,
		at INTEGER NOT NULL,
		PRIMARY KEY (agent, task, what)
	) WITHOUT ROWID;
	CREATE TABLE declined (listing TEXT PRIMARY KEY NOT NULL) WITHOUT ROWID;",
	// An agent that was taken out is deleted once it can't come back.
	"ALTER TABLE specialists ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;",
	// What the person was writing in each task, one of each kind, as JSON.
	"CREATE TABLE task_drafts (
		task INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
		kind TEXT NOT NULL,
		draft TEXT NOT NULL,
		PRIMARY KEY (task, kind)
	) WITHOUT ROWID;",
	// The one that can still come back.
	"ALTER TABLE projects ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;",
	// What the bots were doing and what waited, for when Astreo is closed before it ends.
	"CREATE TABLE bot_left (
		id INTEGER PRIMARY KEY CHECK (id = 1),
		content TEXT NOT NULL
	);",
	// What the windows of other computers asked and was heard, by the run of each one. The last that
	// asked is the last row.
	"CREATE TABLE asked (
		id INTEGER PRIMARY KEY,
		run INTEGER NOT NULL UNIQUE,
		numbers TEXT NOT NULL
	);",
	// The last number given to a note of each task. An answer to one that was removed is not for
	// another.
	"ALTER TABLE tasks ADD COLUMN last_note INTEGER NOT NULL DEFAULT 0;
	UPDATE tasks SET last_note = (SELECT coalesce(max(id), 0) FROM notes WHERE task = tasks.id);",
	// The hosts that the person lets the tasks of each project get into.
	"CREATE TABLE hosts (
		project INTEGER PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
		content TEXT NOT NULL
	);",
];

pub(super) fn version(db: &Connection) -> Result<u32, StoreError> {
	Ok(db.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// Brings the database up to the last of `migrations`, each in a transaction of its own, so one that
/// fails leaves what the one before it left.
pub(super) fn migrate(db: &mut Connection, migrations: &[&str]) -> Result<(), StoreError> {
	for (number, sql) in (1u32..).zip(migrations) {
		let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
		if version(&transaction)? >= number {
			continue;
		}
		transaction.execute_batch(sql)?;
		transaction.pragma_update(None, "user_version", number)?;
		transaction.commit()?;
	}
	Ok(())
}
