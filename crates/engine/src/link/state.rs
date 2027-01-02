//! The devices of this computer, for the engine: who they are, and the door that lets them in, which
//! is open only while there is some or one is being added.

use std::{
	collections::{HashMap, HashSet},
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
	door::{CodeEnd, Door, Event, Newcomer, Paired},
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
	/// None is coming, or the one that came is not the person's.
	Stop,
	/// The one of [`Linking::Asks`] is the person's.
	LetIn,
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
	/// Who is called so has the code, and waits for the person to let it in.
	Asks {
		name: String,
	},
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
	/// What is opened in any other. The code doesn't go in it: everybody in the network hears it.
	pub page: String,
	/// What opens Astreo in it. It is copied, and not shown: it has more than the code.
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
	/// The numbers of what each window of another computer asked, by its run.
	pub(super) asked: HashMap<u64, HashSet<u64>>,
	adding: Option<Linking>,
	/// The window where the person adds it, and the only one that is told the code.
	adder: Viewer,
	newcomer: Option<Newcomer>,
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

	pub(super) fn waits(&self) -> bool {
		self.words.is_some()
	}
}

impl State {
	/// The devices that there are can come in from now on.
	pub(crate) fn load_devices(&mut self) {
		self.load_asked();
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
				let asker = self.clients.asker();
				if self.links.adder != asker {
					self.stop_adding_device();
					self.links.adder = asker;
				}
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
			LinkCommand::Stop => return self.stop_adding_device_for(self.clients.asker()),
			LinkCommand::LetIn => return self.let_device_in(self.clients.asker()),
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

	fn stop_adding_device(&mut self) {
		if let Some(door) = &self.links.door {
			door.stop_waiting();
		}
		(self.links.words, self.links.newcomer) = (None, None);
		if self.links.adding.take().is_some() {
			self.tell_linking();
		}
		self.close_door_if_unused();
	}

	/// Who leaves doesn't add a device any more: nobody would see who comes with the code.
	pub(crate) fn stop_adding_device_for(&mut self, viewer: Viewer) {
		if self.links.adder == viewer {
			self.stop_adding_device();
		}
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

	fn tell_linking(&self) {
		let linking = self.links.adding.clone().map(Arc::new);
		(self.clients).tell_only(self.links.adder, Update::Linking(linking));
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
			Event::Comes(newcomer) => {
				back.apply(move |state| state.device_asks(newcomer));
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
		let until = match &self.links.adding {
			Some(Linking::Waiting(waiting)) => waiting.until,
			// It is at the door already, whatever the address is now.
			Some(Linking::Asks { .. }) => return,
			_ => {
				door.wait_for_device(words.clone());
				SystemTime::now() + pair::LASTS
			}
		};
		let invitations: Vec<Invitation> =
			at.iter().filter_map(|it| door.invitation(*it)).collect();
		// Somebody has just used the code, and it is about to be said who.
		let Some(Invitation { code, .. }) = invitations.first().copied() else {
			return;
		};
		let way = |invitation: &Invitation| {
			Some(Way {
				address: invitation.address,
				mac: Door::to_paste("mac", invitation)?,
				linux: Door::to_paste("linux", invitation)?,
				page: format!("http://{}", invitation.address),
				invitation: invitation.to_string(),
			})
		};
		self.links.adding = Some(Linking::Waiting(Waiting {
			code,
			until,
			ways: invitations.iter().filter_map(way).collect(),
		}));
	}

	/// Somebody has the code. If all it has is that, the person says whether it is theirs.
	fn device_asks(&mut self, mut newcomer: Newcomer) {
		// The person didn't wait.
		if self.links.words.is_none() {
			return;
		}
		// It is a name to read, whatever it brings.
		newcomer.name = (newcomer.name.chars())
			.filter(|letter| !letter.is_control())
			.take(80)
			.collect();
		let (name, is_sure) = (newcomer.name.clone(), newcomer.is_sure);
		self.links.adding = Some(Linking::Asks { name });
		self.links.newcomer = Some(newcomer);
		if is_sure {
			self.let_device_in(self.links.adder);
		} else {
			self.tell_linking();
		}
	}

	fn let_device_in(&mut self, viewer: Viewer) {
		if self.links.adder != viewer {
			return;
		}
		let (Some(door), Some(newcomer)) = (&self.links.door, self.links.newcomer.take()) else {
			return;
		};
		let (paired, name) = (newcomer.paired.clone(), newcomer.name.clone());
		if door.add(newcomer) {
			self.add_device(paired, name);
		} else {
			self.code_ended(CodeEnd::Left);
		}
	}

	fn code_ended(&mut self, end: CodeEnd) {
		if self.links.words.take().is_some() {
			self.links.newcomer = None;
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
		self.links.words = None;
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
				self.links.adding = Some(Linking::Failed {
					detail: error.to_string(),
				});
				self.tell_linking();
				return self.close_door_if_unused();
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
		let print = self.links.devices[at].paired.print;
		let gone = self.store.as_ref().map(|store| {
			let db = store.db();
			db.execute("DELETE FROM devices WHERE id = ?1", [device.0])
		});
		if let Some(Err(error)) = gone {
			// It would come in again the next time that Astreo starts: it stays in the list, for the
			// person to take it out again.
			self.tell(Update::Failed(StoreError::from(error).into()));
		} else {
			self.links.devices.remove(at);
		}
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
