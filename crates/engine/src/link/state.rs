//! The devices of this computer, for the engine: who they are, and the door that lets them in, which
//! is open only while there is some or one is being added.

use std::{
	io,
	net::SocketAddr,
	path::{Path, PathBuf},
	sync::Arc,
	time::SystemTime,
};

use serde::{Deserialize, Serialize};
use tokio::{sync::watch, task::spawn_local};

use super::{
	addresses::Listen,
	door::{CodeEnd, Door, Event, Paired},
	identity::{Identity, Print},
	page::Words,
	pair::{self, Code, Invitation},
	visit::{self, Hosting},
	windows,
};
use crate::{
	Agent, AgentRequest, Device, DeviceId, DeviceKind, Found, StoreError, Update,
	clients::Viewer,
	engine::State,
	store::{stamp, time},
};

const PORT: &str = "link_port";

/// What the window asks about the devices that are added.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LinkCommand {
	/// Wait for a device, with a new code. The words are for what the person reads in it.
	Add(Words),
	/// None is coming.
	Stop,
	/// The agents the person has in this device, which said that they can be brought.
	Bring(Vec<Arc<Found>>),
	/// The person takes out the device from itself.
	Leave,
}

/// How adding a device goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Linking {
	/// Finding out where the others can find this computer.
	Opening,
	Waiting(Waiting),
	Joined(DeviceId),
	/// The code is of no use any more.
	Ended(CodeEnd),
	/// This computer is in no network of the person's.
	NoNetwork,
	Failed {
		detail: String,
	},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
	pub code: Code,
	pub until: SystemTime,
	/// By each address of this computer, the best one first.
	pub ways: Vec<Way>,
}

/// How a device comes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
	pub address: SocketAddr,
	/// What is pasted in the terminal of a Mac, and in that of a Linux computer.
	pub mac: String,
	pub linux: String,
	/// What is opened in any other, with the code in it.
	pub page: String,
	/// What opens Astreo in it.
	pub invitation: String,
}

/// A device that the person added.
struct Known {
	device: Device,
	/// Those of the person's that were brought from it.
	agents: Vec<Arc<Found>>,
	paired: Paired,
	/// How many windows it has open here.
	inside: usize,
}

#[derive(Default)]
pub(crate) struct Links {
	listen: Listen,
	me: Option<Arc<Identity>>,
	hosting: Option<Arc<Hosting>>,
	door: Option<Door>,
	/// What an older door says is for nobody.
	turn: u64,
	at: Option<Vec<SocketAddr>>,
	devices: Vec<Known>,
	adding: Option<Linking>,
	/// The person adds a device and waits for the door to say where it is.
	words: Option<Arc<Words>>,
	/// Open while the windows of this computer can come in.
	windows: Option<watch::Sender<bool>>,
}

impl Links {
	pub(crate) fn new(listen: Listen) -> Self {
		Self {
			listen,
			..Self::default()
		}
	}

	/// The agents that were brought from every device.
	pub(crate) fn agents(&self) -> impl Iterator<Item = Arc<Found>> {
		self.devices.iter().flat_map(|known| known.agents.clone())
	}
}

/// The tools of some agents, each once.
fn tools(agents: &[Arc<Found>]) -> Vec<Agent> {
	let mut tools: Vec<Agent> = agents.iter().map(|agent| agent.tool).collect();
	tools.dedup();
	tools
}

#[cfg(test)]
impl Links {
	pub(super) fn is_only_at(&self, address: SocketAddr) {
		self.hosting.as_ref().unwrap().is_at(vec![address]);
	}

	pub(super) fn is_open(&self) -> bool {
		self.door.is_some()
	}
}

impl State {
	/// The devices that there are can come in from now on.
	pub(crate) fn load_devices(&mut self) {
		let Some(store) = &self.store else {
			return;
		};
		let read = (|| -> rusqlite::Result<Vec<Known>> {
			store
				.db()
				.prepare("SELECT id, name, print, knock, since, seen, agents FROM devices")?
				.query_map([], |row| {
					let agents: String = row.get(6)?;
					let (print, knock): (Vec<u8>, Vec<u8>) = (row.get(2)?, row.get(3)?);
					let paired = Print::from_bytes(&print)
						.zip(knock.try_into().ok())
						.map(|(print, knock)| Paired { print, knock });
					// They are in the device, and can be brought again.
					let agents: Vec<Arc<Found>> = serde_json::from_str(&agents).unwrap_or_default();
					let device = Device {
						id: DeviceId(row.get(0)?),
						kind: DeviceKind::Computer,
						name: row.get(1)?,
						last_seen: Some(time(row.get(5)?)),
						since: time(row.get(4)?),
						agent_count: agents.len(),
						agents: tools(&agents),
					};
					Ok((device, agents, paired))
				})?
				// One whose keys can't be read can't come in, and is not one.
				.filter_map(|read| match read {
					Ok((device, agents, paired)) => Some(Ok(Known {
						device,
						agents,
						paired: paired?,
						inside: 0,
					})),
					Err(error) => Some(Err(error)),
				})
				.collect()
		})();
		match read {
			Ok(devices) => self.links.devices = devices,
			Err(error) => return self.tell(Update::Failed(StoreError::from(error).into())),
		}
		self.tell_devices();
		if !self.links.devices.is_empty()
			&& let Err(error) = self.open_door()
		{
			self.tell(Update::Failed(StoreError::from(error).into()));
		}
	}

	pub(crate) fn link_command(&mut self, command: LinkCommand) {
		match command {
			LinkCommand::Add(words) => {
				self.links.words = Some(Arc::new(words));
				self.links.adding = Some(Linking::Opening);
				if let Err(error) = self.open_door() {
					self.links.words = None;
					self.links.adding = Some(Linking::Failed {
						detail: error.to_string(),
					});
				}
				self.wait_for_device();
			}
			LinkCommand::Stop => {
				if let Some(door) = &self.links.door {
					door.stop_waiting();
				}
				(self.links.words, self.links.adding) = (None, None);
				self.close_door_if_unused();
			}
			LinkCommand::Bring(agents) => return self.bring_agents(agents),
			LinkCommand::Leave => {
				if let Some(device) = self.asking_device(self.clients.asker()) {
					self.forget_device(device);
				}
				return;
			}
		}
		self.tell_linking();
	}

	/// Keeps those of the device that sends them, in place of the ones there were of it.
	fn bring_agents(&mut self, mut agents: Vec<Arc<Found>>) {
		let Some(device) = self.asking_device(self.clients.asker()) else {
			return;
		};
		for agent in &mut agents {
			let agent = Arc::make_mut(agent);
			// It names a file of the other computer, and here there may be one in the same place.
			agent.path = PathBuf::from(format!("device {}", device.0))
				.join(agent.path.strip_prefix("/").unwrap_or(&agent.path));
			agent.project = None;
		}
		if let Some(store) = &self.store {
			let text = serde_json::to_string(&agents).expect("an agent is plain data");
			let keep = "UPDATE devices SET agents = ?2 WHERE id = ?1";
			if let Err(error) = store.db().execute(keep, (device.0, text)) {
				return self.tell(Update::Failed(StoreError::from(error).into()));
			}
		}
		let mut devices = self.links.devices.iter_mut();
		if let Some(known) = devices.find(|known| known.device.id == device) {
			known.device.agents = tools(&agents);
			known.device.agent_count = agents.len();
			known.agents = agents;
		}
		self.tell_devices();
		self.agents_asked(AgentRequest::Look);
	}

	pub(crate) fn tell_linking(&self) {
		self.tell(Update::Linking(self.links.adding.clone().map(Arc::new)));
	}

	fn hosting(&mut self) -> io::Result<Arc<Hosting>> {
		let folder = self.data_folder().ok_or(io::ErrorKind::NotFound)?;
		let pictures = vec![self.copies(), folder.join(crate::previews::FOLDER)];
		let back = self.back_for_all();
		let hosting = (self.links.hosting)
			.get_or_insert_with(|| Arc::new(Hosting::new(back.engine(), folder, pictures)));
		Ok(hosting.clone())
	}

	/// The windows of this computer come in by `socket`, as long as the engine is there.
	pub(crate) fn let_windows_in(&mut self, socket: &Path) -> io::Result<()> {
		let (open, is_open) = watch::channel(false);
		windows::attend(socket, self.hosting()?, is_open)?;
		self.links.windows = Some(open);
		Ok(())
	}

	fn open_door(&mut self) -> io::Result<()> {
		if self.links.door.is_some() {
			return Ok(());
		}
		let hosting = self.hosting()?;
		let folder = self.data_folder().ok_or(io::ErrorKind::NotFound)?;
		let me = match &self.links.me {
			Some(me) => me.clone(),
			None => Identity::open(&folder)?,
		};
		self.links.me = Some(me.clone());
		let back = self.back_for_all();
		self.links.turn += 1;
		let turn = self.links.turn;
		let tell = move |event| match event {
			Event::In(device, stream, out) => {
				let hosting = hosting.clone();
				// How it ended is of no use: it comes back if it wants.
				spawn_local(async move {
					visit::attend(*stream, hosting, Some(device), out)
						.await
						.ok();
				});
			}
			Event::At(at) => {
				hosting.is_at(at.clone());
				back.apply(move |state| state.door_is_at(turn, at));
			}
			Event::New { paired, name } => {
				back.apply(move |state| state.add_device(paired, name));
			}
			Event::CodeEnded(end) => {
				back.apply(move |state| state.code_ended(end));
			}
		};
		let devices = self.links.devices.iter().map(|it| it.paired.clone());
		let port = self.link_port();
		let door = Door::open(
			me,
			crate::computer::name(),
			self.links.listen.clone(),
			port,
			devices.collect(),
			tell,
		)?;
		self.links.door = Some(door);
		self.links.at = None;
		Ok(())
	}

	fn close_door_if_unused(&mut self) {
		if self.links.devices.is_empty() && self.links.words.is_none() {
			self.leave_links();
		}
	}

	/// Nobody else comes in.
	pub(crate) fn leave_links(&mut self) {
		self.links.door = None;
		self.links.at = None;
	}

	/// No window of this computer is attended any more.
	pub(crate) fn leave_windows(&mut self) {
		self.links.windows = None;
	}

	fn link_port(&self) -> Option<u16> {
		let store = self.store.as_ref()?;
		let select = "SELECT value FROM settings WHERE key = ?1";
		let port: String = (store.db())
			.query_row(select, [PORT], |row| row.get(0))
			.ok()?;
		port.parse().ok()
	}

	fn door_is_at(&mut self, turn: u64, at: Vec<SocketAddr>) {
		if turn != self.links.turn || self.links.door.is_none() {
			return;
		}
		if let Some(address) = at.first()
			&& self.link_port() != Some(address.port())
			&& let Some(store) = &self.store
		{
			let keep = "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)";
			let kept = store.db().execute(keep, (PORT, address.port().to_string()));
			if let Err(error) = kept {
				self.tell(Update::Failed(StoreError::from(error).into()));
			}
		}
		self.links.at = Some(at);
		if self.links.words.is_some() {
			self.wait_for_device();
			self.tell_linking();
		}
	}

	/// Gives a code, once it is known where this computer is. With one already given it is the same,
	/// in the addresses of now.
	fn wait_for_device(&mut self) {
		let (Some(door), Some(at), Some(words)) =
			(&self.links.door, &self.links.at, &self.links.words)
		else {
			return;
		};
		if at.is_empty() {
			self.links.adding = Some(Linking::NoNetwork);
			return;
		}
		let (code, until) = match &self.links.adding {
			Some(Linking::Waiting(waiting)) => (waiting.code, waiting.until),
			_ => {
				let code = door.wait_for_device(words.clone());
				(code, SystemTime::now() + pair::LASTS)
			}
		};
		let print = self.links.me.as_ref().map(|me| me.print());
		let way = |address: &SocketAddr| Way {
			address: *address,
			mac: door.to_paste("mac", *address, code),
			linux: door.to_paste("linux", *address, code),
			page: format!("http://{address}/#{code}"),
			invitation: Invitation {
				address: *address,
				code,
				computer: print,
			}
			.to_string(),
		};
		self.links.adding = Some(Linking::Waiting(Waiting {
			code,
			until,
			ways: at.iter().map(way).collect(),
		}));
	}

	fn code_ended(&mut self, end: CodeEnd) {
		if self.links.words.take().is_some() {
			self.links.adding = Some(Linking::Ended(end));
			self.tell_linking();
			self.close_door_if_unused();
		}
	}

	fn add_device(&mut self, paired: Paired, name: String) {
		let Some(store) = &self.store else {
			return;
		};
		let now = SystemTime::now();
		// It is a name to read, whatever it brings.
		let name: String = (name.chars().filter(|letter| !letter.is_control()))
			.take(80)
			.collect();
		let kept = store.db().query_row(
			"INSERT INTO devices (name, print, knock, since, seen, agents)
				VALUES (?1, ?2, ?3, ?4, ?4, '[]')
				ON CONFLICT (print) DO UPDATE SET name = ?1, knock = ?3, seen = ?4
				RETURNING id",
			(&name, paired.print.bytes(), &paired.knock, stamp(now)),
			|row| row.get(0),
		);
		let id = match kept {
			Ok(id) => DeviceId(id),
			Err(error) => {
				// It would be let in only until Astreo closes, and nobody would know why.
				if let Some(door) = &self.links.door {
					door.forget(paired.print);
				}
				return self.tell(Update::Failed(StoreError::from(error).into()));
			}
		};
		let before = (self.links.devices.iter_mut()).find(|known| known.device.id == id);
		match before {
			Some(known) => {
				known.paired = paired;
				known.device.name = name;
			}
			None => self.links.devices.push(Known {
				device: Device {
					id,
					kind: DeviceKind::Computer,
					name,
					last_seen: Some(now),
					since: now,
					agents: Vec::new(),
					agent_count: 0,
				},
				agents: Vec::new(),
				paired,
				inside: 0,
			}),
		}
		self.links.words = None;
		self.links.adding = Some(Linking::Joined(id));
		self.tell_devices();
		self.tell_linking();
	}

	fn tell_devices(&mut self) {
		let devices = self.links.devices.iter().map(|known| known.device.clone());
		let devices = devices.collect();
		self.change_computer(|computer| computer.devices = devices);
	}

	/// A window of that device opens. False if it is not one of them any more.
	pub(crate) fn device_comes(&mut self, print: Print) -> bool {
		let mut devices = self.links.devices.iter_mut();
		let Some(known) = devices.find(|known| known.paired.print == print) else {
			return false;
		};
		known.inside += 1;
		known.device.last_seen = None;
		self.tell_devices();
		true
	}

	pub(crate) fn device_goes(&mut self, print: Print) {
		let mut devices = self.links.devices.iter_mut();
		let Some(known) = devices.find(|known| known.paired.print == print) else {
			return;
		};
		known.inside = known.inside.saturating_sub(1);
		if known.inside > 0 {
			return;
		}
		let (id, now) = (known.device.id, SystemTime::now());
		known.device.last_seen = Some(now);
		if let Some(store) = &self.store {
			let seen = "UPDATE devices SET seen = ?2 WHERE id = ?1";
			// It is only to read when it was here.
			store.db().execute(seen, (id.0, stamp(now))).ok();
		}
		self.tell_devices();
	}

	/// Takes a device out. What it has open ends, and it can't come in any more.
	pub(crate) fn forget_device(&mut self, device: DeviceId) {
		let mut devices = self.links.devices.iter();
		let Some(at) = devices.position(|known| known.device.id == device) else {
			return self
				.change_computer(|computer| computer.devices.retain(|known| known.id != device));
		};
		if let Some(store) = &self.store {
			let gone = store
				.db()
				.execute("DELETE FROM devices WHERE id = ?1", [device.0]);
			// It would come in again the next time that Astreo starts: the person has to know.
			if let Err(error) = gone {
				self.tell(Update::Failed(StoreError::from(error).into()));
			}
		}
		let print = self.links.devices.remove(at).paired.print;
		if let Some(door) = &self.links.door {
			door.forget(print);
		}
		self.clients.forget(print);
		self.tell_devices();
		if self.data.agents.ready {
			self.agents_asked(AgentRequest::Look);
		}
		self.close_door_if_unused();
	}

	/// Which device it is that asks, if it is not the window of this computer.
	pub(crate) fn asking_device(&self, viewer: Viewer) -> Option<DeviceId> {
		let print = self.clients.device(viewer)?;
		let mut devices = self.links.devices.iter();
		Some(devices.find(|it| it.paired.print == print)?.device.id)
	}
}
