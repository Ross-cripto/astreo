//! Those that the engine works for: the window of this computer, and those of the devices that work
//! with it from another one. All hear what there is; what only matters to who asked is for them.

use std::{
	collections::HashMap,
	sync::atomic::{AtomicU64, Ordering},
};

use async_channel::Sender;

use crate::{Reached, Update, browse::Browsing, engine::State, link::Print};

/// Each window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Viewer(u64);

impl Viewer {
	/// The window of this computer.
	pub(crate) const HERE: Self = Self(0);

	/// One that comes now from another computer.
	pub(crate) fn new() -> Self {
		static LAST: AtomicU64 = AtomicU64::new(0);
		Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
	}
}

pub(crate) struct Clients {
	updates: HashMap<Viewer, Client>,
	/// For whom the engine works now. Nobody, when it does something of its own.
	asking: Option<Viewer>,
	/// Who asks has just come, and what is told now is only for them.
	greeting: bool,
	/// Whose is what [`State::browsing`] has.
	seated: Viewer,
	/// What the others look at of the code.
	browsing: HashMap<Viewer, Browsing>,
}

struct Client {
	updates: Sender<Update>,
	/// `None` for the windows of this computer.
	device: Option<Print>,
}

/// Who wants to know it.
enum Audience {
	All,
	/// Only who asked for what this answers.
	Asker,
	/// Who asked, and if they are no longer there, whoever is.
	AskerOrAll,
}

impl Audience {
	/// Without a default: whoever adds something to tell says here whom it is for.
	fn of(update: &Update) -> Self {
		match update {
			Update::Added(_)
			| Update::Started(_)
			| Update::Code(..)
			| Update::Place(_)
			| Update::Linking(_)
			| Update::Heard(_)
			| Update::Reached(Reached::Lines { .. } | Reached::Copied { .. }) => Self::Asker,
			Update::Failed(_) => Self::AskerOrAll,
			Update::World(_)
			| Update::Conversation(..)
			| Update::Changes(..)
			| Update::Desk(..)
			| Update::Review(..)
			| Update::Settings(_)
			| Update::Bot(..)
			| Update::Talk(..)
			| Update::Memory(_)
			| Update::Computer(_)
			| Update::Agents(_)
			| Update::Board(_)
			| Update::Reached(
				Reached::Lately(_) | Reached::Closed(_) | Reached::Files(..) | Reached::AtHand(..),
			)
			| Update::Web(..)
			| Update::Writers(_)
			| Update::Pull(..)
			| Update::Adding(_)
			| Update::Terminals(..)
			| Update::Drafts(_)
			| Update::TaskDrafts(_)
			| Update::Bases(..)
			| Update::Available(_)
			| Update::Summary(..)
			| Update::TasksPage(..)
			| Update::Usage(_)
			| Update::Accounts(_)
			| Update::Harnesses(_)
			| Update::HarnessTalk(..)
			| Update::Helping(..)
			| Update::Release(_)
			| Update::Newer(_)
			| Update::Inbox(_)
			| Update::There(_)
			| Update::Keys(_) => Self::All,
		}
	}
}

impl Clients {
	pub(crate) fn new(here: Sender<Update>) -> Self {
		Self {
			updates: HashMap::from([(
				Viewer::HERE,
				Client {
					updates: here,
					device: None,
				},
			)]),
			asking: None,
			greeting: false,
			seated: Viewer::HERE,
			browsing: HashMap::new(),
		}
	}

	pub(crate) fn asking(&self) -> Option<Viewer> {
		self.asking
	}

	/// Who asks, or the window of this computer when nobody does.
	pub(crate) fn asker(&self) -> Viewer {
		self.asking.unwrap_or_default()
	}

	/// Whether it still has something to ask.
	pub(crate) fn has(&self, viewer: Viewer) -> bool {
		self.updates.contains_key(&viewer)
	}

	pub(crate) fn device(&self, viewer: Viewer) -> Option<Print> {
		self.updates.get(&viewer)?.device
	}

	/// Nothing else that it asks is heard.
	pub(crate) fn forget(&mut self, device: Print) {
		(self.updates).retain(|_, client| client.device != Some(device));
	}

	/// Whatever the engine works for now.
	pub(crate) fn tell_only(&self, viewer: Viewer, update: Update) {
		if let Some(client) = self.updates.get(&viewer) {
			client.updates.try_send(update).ok();
		}
	}

	// Nobody listens once a window is gone, and then it is about to leave, or the engine to end.
	pub(crate) fn tell(&self, update: Update) {
		let asker = self.asking.and_then(|asking| self.updates.get(&asking));
		let audience = if self.greeting {
			Audience::Asker
		} else {
			Audience::of(&update)
		};
		match (audience, asker, self.asking) {
			(Audience::Asker | Audience::AskerOrAll, Some(asker), _) => {
				asker.updates.try_send(update).ok();
			}
			// It was for somebody that is gone.
			(Audience::Asker, None, Some(_)) => {}
			_ => {
				for client in self.updates.values() {
					client.updates.try_send(update.clone()).ok();
				}
			}
		}
	}
}

impl State {
	/// What is done from now on is for them.
	pub(crate) fn work_for(&mut self, asking: Option<Viewer>) {
		self.clients.asking = asking;
		if let Some(viewer) = asking
			&& viewer != self.clients.seated
		{
			let theirs = self.clients.browsing.remove(&viewer).unwrap_or_default();
			let others = std::mem::replace(&mut self.browsing, theirs);
			let before = std::mem::replace(&mut self.clients.seated, viewer);
			if self.clients.updates.contains_key(&before) {
				self.clients.browsing.insert(before, others);
			}
		}
	}

	/// A window opens in another computer, and is told all there is.
	pub(crate) fn enter(&mut self, viewer: Viewer, device: Option<Print>, updates: Sender<Update>) {
		// It was taken out while it came in.
		if device.is_some_and(|device| !self.device_comes(device)) {
			return;
		}
		let client = Client { updates, device };
		self.clients.updates.insert(viewer, client);
		self.work_for(Some(viewer));
		self.clients.greeting = true;
		if self.store.is_some() {
			self.tell_settings();
		}
		self.tell_harnesses();
		self.tell_harness_talks();
		self.tell_helpings();
		self.tell_world();
		self.tell_computer();
		self.tell_accounts();
		self.tell_inbox();
		self.tell_place();
		self.tell_drafts();
		self.tell_pulls();
		self.tell_addings();
		self.tell_keys();
		self.tell_bots();
		self.tell_places();
		self.tell_webs();
		self.clients.greeting = false;
	}

	pub(crate) fn leave(&mut self, viewer: Viewer) {
		let gone = self.clients.updates.remove(&viewer);
		if let Some(device) = gone.and_then(|client| client.device) {
			self.device_goes(device);
		}
		self.clients.browsing.remove(&viewer);
		self.stop_adding_device_for(viewer);
		if self.clients.seated == viewer {
			self.work_for(Some(Viewer::HERE));
		}
		self.pages.leave(viewer);
		self.leave_bot(viewer);
		self.accounts.leave(viewer);
		self.ringer.leave(viewer);
	}
}
