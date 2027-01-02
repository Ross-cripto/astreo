//! Who thinks for the bots: a session of Claude or Codex for each one, closed in by the system in a
//! folder with nothing in it. All it knows and all it does goes through its tools, and what those do
//! is decided here and not by the model.

mod act;
mod agents;
mod card;
mod helper;
mod inputs;
mod less;
mod look;
mod others;
mod place;
mod run;
mod scene;
mod seat;
mod upload;
mod web;
mod words;

#[cfg(test)]
mod tests;

use std::{
	collections::HashMap,
	env,
	path::PathBuf,
	sync::{
		Arc, Mutex,
		mpsc::{self, Sender},
	},
	thread::{self, JoinHandle},
};

use place::Nest;
use seat::{Bring, Idle, Key, Note, Seat, Times};
use web::{Opener, Web};

use crate::{
	BotId, ProjectId,
	bots::{Mind, Turn, Voice},
};

/// Thinks for the bots with the agents that the person is signed in to.
pub struct Minds {
	/// The folder of Astreo.
	data: PathBuf,
	/// Where the projects that begin with the helper go.
	projects: PathBuf,
	bring: Bring,
	/// How each one opens its browser.
	browse: Option<Opener>,
	times: Times,
	idle: Arc<Idle>,
	seats: Mutex<Seats>,
}

#[derive(Default)]
struct Seats {
	of: HashMap<Key, (Sender<Note>, JoinHandle<()>)>,
	ending: Vec<JoinHandle<()>>,
}

impl Minds {
	/// `data` is the folder of Astreo.
	pub fn new(data: impl Into<PathBuf>) -> Self {
		let browse: Opener = Arc::new(web::open);
		Self::with(
			data.into(),
			env::home_dir().unwrap_or_default().join("Astreo"),
			Arc::new(place::bring),
			Some(browse),
			Times::default(),
		)
	}

	fn with(
		data: PathBuf,
		projects: PathBuf,
		bring: Bring,
		browse: Option<Opener>,
		times: Times,
	) -> Self {
		Self {
			data,
			projects,
			bring,
			browse,
			times,
			idle: Arc::default(),
			seats: Mutex::default(),
		}
	}

	fn tell(&self, key: Key, note: Note) {
		let Ok(mut seats) = self.seats.lock() else {
			return;
		};
		let (notes, _) = seats.of.entry(key).or_insert_with(|| {
			let (own, notes) = mpsc::channel();
			let nest = Nest::new(&self.data, &self.projects, key.0, key.1);
			// Where a harness is made there is nothing to look for in the web.
			let browse = self.browse.clone().filter(|_| key.1.is_none());
			let web = browse.map(|browse| Arc::new(Web::new(nest.clone(), browse)));
			let seat = Seat::new(
				key,
				nest,
				self.bring.clone(),
				web,
				self.times,
				self.idle.clone(),
				own.clone(),
			);
			(own, thread::spawn(move || seat.run(&notes)))
		});
		notes.send(note).ok();
	}

	/// Only to who is already there.
	fn tell_known(&self, which: impl Fn(Key) -> bool, note: impl Fn() -> Note) {
		if let Ok(seats) = self.seats.lock() {
			for (_, (notes, _)) in seats.of.iter().filter(|(key, _)| which(**key)) {
				notes.send(note()).ok();
			}
		}
	}
}

impl Mind for Minds {
	fn think(&self, turn: Turn, voice: Voice) {
		self.tell((turn.bot, turn.harness), Note::Think(Box::new(turn), voice));
	}

	fn stop(&self, bot: BotId) {
		self.tell_known(|key| key == (bot, None), || Note::Stop);
	}

	fn projects(&self) -> Option<PathBuf> {
		Some(self.projects.clone())
	}

	fn stop_in_harness(&self, project: ProjectId) {
		self.tell_known(|key| key.1 == Some(project), || Note::Stop);
	}

	fn open(&self, voice: Voice) {
		self.tell((voice.bot, None), Note::Open(voice));
	}

	fn leave(&self, bot: BotId) {
		self.tell_known(|key| key == (bot, None), || Note::Leave);
	}

	fn forget(&self, bot: BotId) {
		let Ok(mut seats) = self.seats.lock() else {
			return;
		};
		let gone: Vec<Key> = (seats.of.keys().copied())
			.filter(|key| key.0 == bot)
			.collect();
		let gone: Vec<_> = gone.iter().filter_map(|key| seats.of.remove(key)).collect();
		let data = self.data.clone();
		seats.ending.retain(|ending| !ending.is_finished());
		seats.ending.push(thread::spawn(move || {
			for (notes, seat) in gone {
				notes.send(Note::End).ok();
				seat.join().ok();
			}
			place::clear(&data, bot);
		}));
	}

	fn close(&self) {
		let Ok(mut seats) = self.seats.lock() else {
			return;
		};
		let Seats { of, ending } = std::mem::take(&mut *seats);
		for (notes, _) in of.values() {
			notes.send(Note::End).ok();
		}
		for seat in of.into_values().map(|(_, seat)| seat).chain(ending) {
			seat.join().ok();
		}
	}
}
