//! The models that each agent said it has.

use std::sync::Arc;

use rusqlite::params;

use super::{
	Store, StoreError,
	records::{from_json, to_json},
};
use crate::{Agent, agent::Model};

impl Store {
	pub(crate) fn agent_models(&self) -> Result<Vec<(Agent, Arc<[Model]>)>, StoreError> {
		let mut query = self.db.prepare("SELECT agent, models FROM agent_models")?;
		let known = query.query_map([], |row| Ok((from_json(row, 0)?, from_json(row, 1)?)))?;
		Ok(known.collect::<rusqlite::Result<_>>()?)
	}

	pub(crate) fn keep_agent_models(
		&self,
		agent: Agent,
		models: &[Model],
	) -> Result<(), StoreError> {
		self.db.execute(
			"INSERT OR REPLACE INTO agent_models (agent, models) VALUES (?1, ?2)",
			params![to_json(&agent), to_json(&models)],
		)?;
		Ok(())
	}
}
