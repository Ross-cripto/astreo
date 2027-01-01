//! What is spent, whoever spends it, and what each agent last said of its account.

use rusqlite::{Connection, params};

use super::{
	Store, StoreError,
	records::{from_json, to_json},
};
use crate::{
	Agent, BotId, ProjectId, TaskId,
	project::Day,
	usage::{RecentTask, Spender, Spending},
};

fn key(spender: Spender) -> (&'static str, i64) {
	match spender {
		Spender::Project(project) => ("project", project.0),
		Spender::Bot(bot) => ("bot", bot.0),
	}
}

/// For who is no longer here, as with all that was theirs.
pub(super) fn forget_spending(db: &Connection, spender: Spender) -> Result<(), StoreError> {
	db.execute(
		"DELETE FROM spending WHERE (kind, spender) = (?1, ?2)",
		key(spender),
	)?;
	Ok(())
}

impl Store {
	pub(crate) fn add_spending(&self, spent: Spending) -> Result<(), StoreError> {
		let (kind, id) = key(spent.spender);
		self.db
			.prepare_cached(
				"INSERT INTO spending (day, kind, spender, agent, tokens) VALUES (?1, ?2, ?3, ?4, ?5)
				ON CONFLICT DO UPDATE SET tokens = tokens + excluded.tokens",
			)?
			.execute(params![
				spent.day.to_string(),
				kind,
				id,
				to_json(&spent.agent),
				i64::try_from(spent.tokens).unwrap_or(i64::MAX),
			])?;
		Ok(())
	}

	pub(crate) fn spending(&self) -> Result<Vec<Spending>, StoreError> {
		let mut all = Vec::new();
		let mut query = self
			.db
			.prepare_cached("SELECT day, kind, spender, agent, tokens FROM spending")?;
		let mut rows = query.query([])?;
		while let Some(row) = rows.next()? {
			let (kind, id): (String, i64) = (row.get(1)?, row.get(2)?);
			let spender = match kind.as_str() {
				"project" => Spender::Project(ProjectId(id)),
				"bot" => Spender::Bot(BotId(id)),
				// Something that only a newer version knows of.
				_ => continue,
			};
			let (Ok(day), Ok(agent)) = (row.get::<_, String>(0)?.parse::<Day>(), from_json(row, 3))
			else {
				continue;
			};
			all.push(Spending {
				day,
				spender,
				agent,
				tokens: row.get::<_, i64>(4)?.max(0) as u64,
			});
		}
		Ok(all)
	}

	/// The last tasks that spent something, closed or not.
	pub(crate) fn recent_tasks(&self) -> Result<Vec<RecentTask>, StoreError> {
		Ok(self
			.db
			.prepare_cached(
				"SELECT task, title, SUM(tokens) AS spent FROM task_use JOIN tasks ON id = task
				GROUP BY task HAVING spent > 0 ORDER BY MAX(day) DESC, task DESC LIMIT 20",
			)?
			.query_map([], |row| {
				Ok(RecentTask {
					task: TaskId(row.get(0)?),
					title: row.get(1)?,
					tokens: row.get::<_, i64>(2)?.max(0) as u64,
				})
			})?
			.collect::<Result<_, _>>()?)
	}

	pub(crate) fn tokens_of(&self, task: TaskId) -> Result<u64, StoreError> {
		let tokens: i64 = self
			.db
			.prepare_cached("SELECT COALESCE(SUM(tokens), 0) FROM task_use WHERE task = ?1")?
			.query_row([task.0], |row| row.get(0))?;
		Ok(tokens.max(0) as u64)
	}

	/// What is kept of the account of each agent. One this version can't read is not there.
	pub(crate) fn accounts<T: serde::de::DeserializeOwned>(
		&self,
	) -> Result<Vec<(Agent, T)>, StoreError> {
		let mut query = self.db.prepare("SELECT agent, content FROM accounts")?;
		let mut rows = query.query([])?;
		let mut accounts = Vec::new();
		while let Some(row) = rows.next()? {
			if let (Ok(agent), Ok(account)) = (from_json(row, 0), from_json(row, 1)) {
				accounts.push((agent, account));
			}
		}
		Ok(accounts)
	}

	pub(crate) fn save_account(
		&self,
		agent: Agent,
		account: &impl serde::Serialize,
	) -> Result<(), StoreError> {
		self.db
			.prepare_cached("INSERT OR REPLACE INTO accounts (agent, content) VALUES (?1, ?2)")?
			.execute(params![to_json(&agent), to_json(account)])?;
		Ok(())
	}
}
