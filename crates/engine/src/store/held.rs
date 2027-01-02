//! The notices that the quiet hours hold back.

use rusqlite::params;

use super::{
	Store, StoreError,
	records::{from_json, to_json},
};
use crate::About;

impl Store {
	/// In the order they came. One this version can't read is not there.
	pub(crate) fn held(&self) -> Result<Vec<About>, StoreError> {
		let mut query = self
			.db
			.prepare("SELECT about FROM held ORDER BY position")?;
		let held = query.query_map([], |row| Ok(from_json(row, 0).ok()))?;
		Ok(held
			.collect::<rusqlite::Result<Vec<_>>>()?
			.into_iter()
			.flatten()
			.collect())
	}

	pub(crate) fn keep_held(&self, held: &[About]) -> Result<(), StoreError> {
		let transaction = self.db.unchecked_transaction()?;
		transaction.execute("DELETE FROM held", [])?;
		for about in held {
			transaction.execute(
				"INSERT INTO held (about) VALUES (?1)",
				params![to_json(about)],
			)?;
		}
		transaction.commit()?;
		Ok(())
	}
}
