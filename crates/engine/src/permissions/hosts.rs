//! The hosts that the person lets all the tasks of a project get into.

use std::{
	collections::{BTreeSet, HashMap},
	thread,
	time::{Duration, Instant},
};

use rusqlite::{Connection, params};

use crate::{Harnesses, ProjectId, StoreError, Update, engine::State, sandbox::HostRule};

const UNDO: Duration = Duration::from_secs(10);

type Hosts = BTreeSet<String>;

/// One that can't be read stays as an error, so that nobody writes over it.
fn read(db: &Connection) -> Result<HashMap<ProjectId, Result<Hosts, StoreError>>, StoreError> {
	let mut query = db.prepare("SELECT project, content FROM hosts")?;
	let rows = query.query_map([], |row| {
		let content: String = row.get(1)?;
		Ok((ProjectId(row.get(0)?), read_one(&content)))
	})?;
	Ok(rows.collect::<Result<_, _>>()?)
}

fn read_one(content: &str) -> Result<Hosts, StoreError> {
	let unread = |detail: String| StoreError::Unread { detail };
	let hosts: Hosts = serde_json::from_str(content).map_err(|error| unread(error.to_string()))?;
	let is_host = |host: &String| HostRule::asked(host).is_ok_and(|rule| rule.name() == host);
	match hosts.iter().find(|host| !is_host(host)) {
		Some(wrong) => Err(unread(format!("{wrong:?} is not the name of a host"))),
		None => Ok(hosts),
	}
}

fn write(db: &Connection, project: ProjectId, hosts: &Hosts) -> Result<(), StoreError> {
	if hosts.is_empty() {
		db.execute("DELETE FROM hosts WHERE project = ?1", [project.0])?;
	} else {
		let content = serde_json::to_string(hosts).expect("they are plain data");
		db.execute(
			"INSERT OR REPLACE INTO hosts (project, content) VALUES (?1, ?2)",
			params![project.0, content],
		)?;
	}
	Ok(())
}

impl Harnesses {
	/// None when they can't be read: nobody knows what the person gave.
	pub fn hosts_of(&self, project: ProjectId) -> impl Iterator<Item = &String> {
		self.hosts.get(&project).into_iter().flatten().flatten()
	}
}

impl State {
	pub(crate) fn read_hosts(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		self.data.harnesses.hosts = read(store.db()).unwrap_or_else(|error| {
			let projects = self.data.world.projects.iter();
			let unknown = projects.map(|project| (project.id, Err(error.clone())));
			unknown.collect()
		});
	}

	/// For the tasks that there are in it and for the ones that come.
	pub(crate) fn give_host_to_project(
		&mut self,
		project: ProjectId,
		host: &str,
	) -> Result<(), StoreError> {
		self.change_hosts(project, |hosts| {
			hosts.insert(host.to_owned());
		})?;
		self.tell_harnesses();
		Ok(())
	}

	/// It closes at once, also where it is open, and for a few seconds it can come back.
	pub(crate) fn close_host(&mut self, project: ProjectId, host: String) {
		if !(self.data.harnesses.hosts_of(project)).any(|known| *known == host) {
			return;
		}
		let closed = self.change_hosts(project, |hosts| {
			hosts.remove(&host);
		});
		if let Err(error) = closed {
			return self.tell(Update::Failed(error.into()));
		}
		self.data.harnesses.closed_host = Some((project, host));
		self.host_closed = Some(Instant::now());
		// With it, the tasks that are open lose it.
		self.tell_harnesses();
		self.work(
			"undo of a host",
			|| thread::sleep(UNDO),
			|state, ()| {
				// Another can have been closed meanwhile.
				if state.host_closed.is_some_and(|at| at.elapsed() >= UNDO) {
					state.host_closed = None;
					state.data.harnesses.closed_host = None;
					state.tell_harnesses();
				}
			},
		);
	}

	pub(crate) fn undo_close_host(&mut self) {
		let Some((project, host)) = self.data.harnesses.closed_host.take() else {
			return;
		};
		self.host_closed = None;
		if let Err(error) = self.give_host_to_project(project, &host) {
			self.tell(Update::Failed(error.into()));
			self.tell_harnesses();
		}
	}

	/// On the disk first: what could not be saved does not hold.
	fn change_hosts(
		&mut self,
		project: ProjectId,
		change: impl FnOnce(&mut Hosts),
	) -> Result<(), StoreError> {
		if self.data.world.project(project).is_none() {
			return Ok(());
		}
		let known = self.data.harnesses.hosts.get(&project).cloned();
		let mut hosts = known.transpose()?.unwrap_or_default();
		change(&mut hosts);
		self.save_hosts(project, &hosts)?;
		let all = &mut self.data.harnesses.hosts;
		if hosts.is_empty() {
			all.remove(&project);
		} else {
			all.insert(project, Ok(hosts));
		}
		Ok(())
	}

	fn save_hosts(&self, project: ProjectId, hosts: &Hosts) -> Result<(), StoreError> {
		let db = self.store.as_ref().map(|store| store.db());
		db.map_or(Ok(()), |db| write(db, project, hosts))
	}

	/// What could not be read is not there any more.
	pub(crate) fn forget_unread_hosts(&self, project: ProjectId) -> Result<(), StoreError> {
		match self.data.harnesses.hosts.get(&project) {
			Some(Err(_)) => self.save_hosts(project, &Hosts::new()),
			_ => Ok(()),
		}
	}
}
