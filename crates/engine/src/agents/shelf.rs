//! What the engine's thread does about agents: reads them when asked, and keeps the ones the person
//! uses.

use std::{
	fs,
	io::{self, Write},
	os::unix::fs::{DirBuilderExt, OpenOptionsExt},
	path::{Path, PathBuf},
	sync::Arc,
	thread,
	time::Instant,
};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{
	Agents, Found, Installed, Listing, Source, Specialist, SpecialistId, Title, When, catalog,
	read::{self, Place},
};
use crate::{Agent, Look, ProjectId, StoreError, TaskId, Update, engine::State, keys::UNDO};

/// What the window asks about agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AgentRequest {
	/// Send what there is, reading it the first time and looking again at the folders.
	Open,
	/// Let the agents of these tools be read, and of no others.
	Allow(Vec<Agent>),
	/// Read the folders again.
	Look,
	/// Use an agent of the market.
	Add(String),
	/// Use a copy of one found on this computer.
	AddFound(PathBuf),
	/// Use one of the market instead of one in use.
	Replace { old: SpecialistId, with: String },
	/// Say when one comes by itself.
	When(SpecialistId, When),
	/// Stop using one. Its original file is not touched.
	Remove(SpecialistId),
	/// See what an agent of the market finds in a task where the one that it does the job of looked. If
	/// it has not looked there it does, on the account of the person, who was told.
	Try { listing: String, task: TaskId },
	/// Leave the trial that goes on, or why the last one failed.
	LeaveTrial,
	/// Never recommend this one of the market again.
	Decline(String),
	/// Use again the last one that was taken out, with all it had found.
	UndoRemove,
	/// Put this in place of what there is, to draw the design.
	#[cfg(feature = "sample")]
	Show(Box<Agents>),
}

const TOOLS: [(Agent, &str); 3] = [
	(Agent::Claude, ".claude"),
	(Agent::Codex, ".codex"),
	(Agent::Cursor, ".cursor"),
];

fn key(tool: Agent) -> &'static str {
	match tool {
		Agent::Claude => "claude",
		Agent::Codex => "codex",
		Agent::Cursor => "cursor",
	}
}

impl State {
	pub(crate) fn agents_asked(&mut self, request: AgentRequest) {
		self.know_agents();
		match request {
			AgentRequest::Open | AgentRequest::Look => self.look_for_agents(),
			AgentRequest::Allow(tools) => {
				for installed in &mut self.data.agents.installed {
					installed.allowed = tools.contains(&installed.tool);
				}
				if let Err(error) = self.keep_allowed(&tools) {
					self.tell(Update::Failed(error.into()));
				}
				self.look_for_agents();
			}
			AgentRequest::Add(listing) => self.add_listed(&listing),
			AgentRequest::AddFound(path) => self.add_found(&path),
			AgentRequest::Replace { old, with } => {
				self.add_listed(&with);
				if self
					.data
					.agents
					.mine
					.iter()
					.any(|mine| mine.id != old && mine.listing.as_deref() == Some(with.as_str()))
				{
					self.data.agents.mine.retain(|mine| mine.id != old);
					self.forget_agent(old);
				}
			}
			AgentRequest::When(id, when) => self.choose_when(id, when),
			AgentRequest::Remove(id) => self.remove_agent(id),
			AgentRequest::Try { listing, task } => self.try_agent(&listing, task),
			AgentRequest::LeaveTrial => self.leave_trial(),
			AgentRequest::Decline(listing) => self.decline_agent(&listing),
			AgentRequest::UndoRemove => self.undo_remove_agent(),
			#[cfg(feature = "sample")]
			AgentRequest::Show(agents) => self.data.agents = *agents,
		}
		self.tell_agents();
	}

	pub(crate) fn tell_agents(&mut self) {
		mark_used(&mut self.data.agents);
		self.count_visits();
		self.data.agents.helper_makes = self.can_make_agents();
		self.tell(Update::Agents(Arc::new(self.data.agents.clone())));
	}

	/// The ones the person uses are in the database until somebody wants them.
	pub(crate) fn know_agents(&mut self) {
		if self.data.agents.ready {
			return;
		}
		let agents = &mut self.data.agents;
		agents.ready = true;
		agents.market = catalog::listings();
		let Some(store) = &self.store else {
			return;
		};
		agents.home = std::env::home_dir();
		match saved(store.db()) {
			Ok((mine, damaged)) => {
				agents.mine = mine;
				if let Some(detail) = damaged {
					self.tell(Update::Failed(StoreError::Damaged { detail }.into()));
				}
			}
			Err(error) => self.tell(Update::Failed(error.into())),
		}
		// Astreo was closed while they could still come back.
		for id in removed(store.db()).unwrap_or_default() {
			self.forget_agent(id);
		}
	}

	/// The tools the person said may be read, as the database has them.
	fn allowed_tools(&self) -> Vec<Agent> {
		let Some(store) = &self.store else {
			return Vec::new();
		};
		let read = || -> rusqlite::Result<Vec<String>> {
			store
				.db()
				.prepare("SELECT tool FROM agent_sources")?
				.query_map([], |row| row.get(0))?
				.collect()
		};
		let kept = read().unwrap_or_default();
		TOOLS
			.into_iter()
			.map(|(tool, _)| tool)
			.filter(|&tool| kept.iter().any(|name| name == key(tool)))
			.collect()
	}

	fn keep_allowed(&self, tools: &[Agent]) -> Result<(), StoreError> {
		let Some(store) = &self.store else {
			return Ok(());
		};
		let db = store.db().unchecked_transaction()?;
		db.execute("DELETE FROM agent_sources", [])?;
		for &tool in tools {
			db.execute(
				"INSERT OR IGNORE INTO agent_sources (tool) VALUES (?1)",
				[key(tool)],
			)?;
		}
		db.commit()?;
		Ok(())
	}

	fn look_for_agents(&mut self) {
		let Some(home) = self.data.agents.home.clone() else {
			return;
		};
		let allowed = self.allowed_tools();
		let projects: Vec<(ProjectId, String, Look, PathBuf)> = self
			.data
			.world
			.projects
			.iter()
			.filter(|project| project.path != home)
			.map(|project| {
				(
					project.id,
					project.name.clone(),
					project.look,
					project.path.clone(),
				)
			})
			.collect();
		self.data.agents.looking = true;
		self.data.agents.pass += 1;
		let pass = self.data.agents.pass;
		self.work(
			"agents",
			move || look(&home, &allowed, &projects),
			move |state, (installed, found)| {
				let agents = &mut state.data.agents;
				// A newer look is on its way.
				if agents.pass != pass {
					return;
				}
				agents.looking = false;
				agents.installed = installed;
				agents.found = found.found;
				agents.found.extend(state.links.agents());
				agents.skipped = found.skipped;
				state.tell_agents();
			},
		);
	}

	fn add_listed(&mut self, key: &str) {
		let agents = &self.data.agents;
		if agents
			.mine
			.iter()
			.any(|mine| mine.listing.as_deref() == Some(key))
		{
			return;
		}
		let Some(listing) = agents.market.iter().find(|listing| listing.key == key) else {
			return;
		};
		let agent = of_market(listing);
		let original = catalog::original(key).map(|text| (Arc::from(text), "md"));
		self.add_agent(agent, original);
	}

	fn add_found(&mut self, path: &Path) {
		let agents = &self.data.agents;
		let used = agents
			.mine
			.iter()
			.any(|mine| matches!(&mine.source, Source::Found { path: known, .. } if known == path));
		let Some(found) = agents.found.iter().find(|found| found.path == path) else {
			return;
		};
		if used {
			return;
		}
		let agent = Specialist {
			id: SpecialistId::default(),
			title: Title::Own {
				name: found.name.clone(),
				summary: found.summary.clone(),
				pitch: None,
			},
			face: found.face,
			manual: found.manual.clone(),
			source: Source::Found {
				tool: found.tool,
				path: found.path.clone(),
				shown: found.shown.clone(),
				machine: found.machine,
			},
			listing: None,
			when: None,
			uses: None,
			doing: None,
		};
		let extension = if found.tool == Agent::Codex {
			"toml"
		} else {
			"md"
		};
		let original = Some((found.original.clone(), extension));
		self.add_agent(agent, original);
	}

	pub(super) fn add_agent(
		&mut self,
		mut agent: Specialist,
		original: Option<(Arc<str>, &'static str)>,
	) {
		// It may be the same one again, or another with its name.
		self.forget_removed_agent();
		let mut copy = None;
		if let Some(store) = &self.store {
			match insert(store.db(), &agent) {
				Ok(id) => agent.id = id,
				Err(error) => {
					self.tell(Update::Failed(error.into()));
					return;
				}
			}
			copy = copies(store.db()).zip(original);
		} else {
			let last = self.data.agents.mine.iter().map(|mine| mine.id.0).max();
			agent.id = SpecialistId(last.unwrap_or(0) + 1);
		}
		if let Some((folder, (text, extension))) = copy {
			let path = folder.join(format!("{}.{extension}", agent.id.0));
			self.work(
				"agent copy",
				move || write_private(&path, &text),
				|state, written| {
					if let Err(error) = written {
						state.tell(Update::Failed(StoreError::from(error).into()));
					}
				},
			);
		}
		self.data.agents.mine.push(Arc::new(agent));
	}

	fn choose_when(&mut self, id: SpecialistId, when: When) {
		let mut mine = self.data.agents.mine.iter_mut();
		let Some(agent) = mine.find(|agent| agent.id == id) else {
			return;
		};
		Arc::make_mut(agent).when = Some(when);
		let agent = agent.clone();
		if let Err(error) = self.keep_changed(&agent) {
			self.tell(Update::Failed(error.into()));
		}
	}

	/// Writes one again where it is kept.
	pub(super) fn keep_changed(&self, agent: &Specialist) -> Result<(), StoreError> {
		match &self.store {
			Some(store) => replace(store.db(), agent),
			None => Ok(()),
		}
	}

	/// It stops working at once. What the person wrote in it and what it found is deleted only when it
	/// can't come back any more.
	fn remove_agent(&mut self, id: SpecialistId) {
		if let Err(error) = self.mark_removed(id, true) {
			self.tell(Update::Failed(error.into()));
			return;
		}
		let agents = &mut self.data.agents;
		let Some(position) = agents.mine.iter().position(|mine| mine.id == id) else {
			return;
		};
		let agent = agents.mine.remove(position);
		agents.removed_at = Some(Instant::now());
		if let Some(before) = agents.removed.replace(agent) {
			self.forget_agent(before.id);
		}
		self.work(
			"undo of an agent",
			|| thread::sleep(UNDO),
			|state, ()| {
				// Another may have gone meanwhile, or the same one again.
				if (state.data.agents.removed_at).is_some_and(|at| at.elapsed() >= UNDO) {
					state.forget_removed_agent();
					state.tell_agents();
				}
			},
		);
	}

	fn mark_removed(&self, id: SpecialistId, removed: bool) -> Result<(), StoreError> {
		if let Some(store) = &self.store {
			store.db().execute(
				"UPDATE specialists SET removed = ?2 WHERE id = ?1",
				params![id.0, removed],
			)?;
		}
		Ok(())
	}

	fn forget_removed_agent(&mut self) {
		if let Some(agent) = self.data.agents.removed.take() {
			self.forget_agent(agent.id);
		}
	}

	fn undo_remove_agent(&mut self) {
		let Some(agent) = self.data.agents.removed.clone() else {
			return;
		};
		if let Err(error) = self.mark_removed(agent.id, false) {
			self.tell(Update::Failed(error.into()));
			return;
		}
		let agents = &mut self.data.agents;
		agents.removed = None;
		let position = agents.mine.partition_point(|mine| mine.id.0 < agent.id.0);
		agents.mine.insert(position, agent);
	}

	fn forget_agent(&mut self, id: SpecialistId) {
		if let Some(store) = &self.store {
			if let Err(error) = store
				.db()
				.execute("DELETE FROM specialists WHERE id = ?1", params![id.0])
			{
				self.tell(Update::Failed(StoreError::from(error).into()));
				return;
			}
			if let Some(folder) = copies(store.db()) {
				self.work(
					"agent copy",
					move || {
						// Only Astreo's own copy. It may not be there, which is as wanted.
						for extension in ["md", "toml"] {
							fs::remove_file(folder.join(format!("{}.{extension}", id.0))).ok();
						}
					},
					|_, ()| {},
				);
			}
		}
	}
}

/// One of the market as it is when it is taken, before it has a number.
pub(crate) fn of_market(listing: &Listing) -> Specialist {
	Specialist {
		id: SpecialistId::default(),
		title: listing.title.clone(),
		face: listing.face,
		manual: listing.manual.clone(),
		source: Source::Included,
		listing: Some(listing.key.clone()),
		when: None,
		uses: None,
		doing: None,
	}
}

/// Says on the market and on what was found which ones are in use.
fn mark_used(agents: &mut Agents) {
	for listing in &mut agents.market {
		let added = agents
			.mine
			.iter()
			.any(|mine| mine.listing.as_deref() == Some(listing.key.as_str()));
		if listing.added != added {
			Arc::make_mut(listing).added = added;
		}
	}
	for found in &mut agents.found {
		let used = agents
			.mine
			.iter()
			.any(|mine| matches!(&mine.source, Source::Found { path, .. } if *path == found.path));
		if found.in_use != used {
			Arc::make_mut(found).in_use = used;
		}
	}
}

/// How many agents of the person's each tool of this computer has. Their files are only counted: to
/// read them they have to say yes first.
pub fn see_own_agents() -> Vec<(Agent, usize)> {
	let Some(home) = std::env::home_dir() else {
		return Vec::new();
	};
	let seen = TOOLS.map(|(tool, folder)| {
		let folder = home.join(folder).join("agents");
		(tool, read::count(tool, &folder))
	});
	seen.into_iter().filter(|(_, count)| *count > 0).collect()
}

/// Those of these tools, for the computer this one is a device of.
pub fn read_own_agents(tools: &[Agent]) -> Vec<Arc<Found>> {
	let Some(home) = std::env::home_dir() else {
		return Vec::new();
	};
	look(&home, tools, &[]).1.found
}

/// Which tools are here and the agents of the ones that may be read.
fn look(
	home: &Path,
	allowed: &[Agent],
	projects: &[(ProjectId, String, Look, PathBuf)],
) -> (Vec<Installed>, read::Reading) {
	let mut installed = Vec::new();
	let mut places = Vec::new();
	for (tool, folder) in TOOLS {
		if !home.join(folder).is_dir() {
			continue;
		}
		let allowed = allowed.contains(&tool);
		installed.push(Installed {
			tool,
			folder: format!("~/{folder}/agents"),
			allowed,
		});
		if !allowed {
			continue;
		}
		places.push(Place {
			tool,
			folder: home.join(folder).join("agents"),
			within: None,
			shown: format!("~/{folder}/agents"),
			project: None,
		});
		for (id, name, look, path) in projects {
			places.push(Place {
				tool,
				folder: path.join(folder).join("agents"),
				within: Some(path.clone()),
				shown: format!("{name}/{folder}/agents"),
				project: Some((*id, name.clone(), *look)),
			});
		}
	}
	(installed, read::read(&places))
}

type Saved = (Vec<Arc<Specialist>>, Option<String>);

/// The agents in use, and what was wrong with the ones that can't be read, which are left there.
fn saved(db: &Connection) -> Result<Saved, StoreError> {
	let mut query = db.prepare("SELECT id, data FROM specialists WHERE removed = 0 ORDER BY id")?;
	let mut rows = query.query([])?;
	let mut mine = Vec::new();
	let mut damaged = None;
	while let Some(row) = rows.next()? {
		match serde_json::from_str::<Specialist>(&row.get::<_, String>(1)?) {
			Ok(mut agent) => {
				agent.id = SpecialistId(row.get(0)?);
				mine.push(Arc::new(agent));
			}
			Err(error) => damaged = Some(error.to_string()),
		}
	}
	Ok((mine, damaged))
}

fn removed(db: &Connection) -> rusqlite::Result<Vec<SpecialistId>> {
	db.prepare("SELECT id FROM specialists WHERE removed = 1")?
		.query_map([], |row| row.get(0).map(SpecialistId))?
		.collect()
}

fn insert(db: &Connection, agent: &Specialist) -> Result<SpecialistId, StoreError> {
	db.execute("INSERT INTO specialists (data) VALUES (?1)", [data(agent)?])?;
	Ok(SpecialistId(db.last_insert_rowid()))
}

fn replace(db: &Connection, agent: &Specialist) -> Result<(), StoreError> {
	db.execute(
		"UPDATE specialists SET data = ?2 WHERE id = ?1",
		params![agent.id.0, data(agent)?],
	)?;
	Ok(())
}

/// What is kept of one. Where it has looked is in a table of its own.
fn data(agent: &Specialist) -> Result<String, StoreError> {
	let agent = Specialist {
		uses: None,
		doing: None,
		..agent.clone()
	};
	serde_json::to_string(&agent).map_err(|error| StoreError::Other {
		detail: error.to_string(),
	})
}

/// Where the copies of the agents' files go: beside the database.
fn copies(db: &Connection) -> Option<PathBuf> {
	let database = Path::new(db.path()?);
	Some(database.parent()?.join("agents"))
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
	if let Some(folder) = path.parent() {
		fs::DirBuilder::new()
			.recursive(true)
			.mode(0o700)
			.create(folder)?;
	}
	fs::OpenOptions::new()
		.write(true)
		.create(true)
		.truncate(true)
		.mode(0o600)
		.open(path)?
		.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests;
