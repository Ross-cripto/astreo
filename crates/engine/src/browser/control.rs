//! What a bot does with its browser.
//!
//! The person can take the page at any moment. From then on the bot neither sees it nor touches it,
//! not even with something it had started, until it is given back. Paying, sending and signing in are
//! always the person's: the page is asked what each part is right before it is touched, and a form
//! that the page tries to send on its own doesn't leave.

use std::{
	sync::{
		Arc,
		mpsc::{self, Receiver},
	},
	time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
	frame,
	input::{Input, Key, Modifiers, MouseButton, Spot},
	page::{Area, Page, area},
};

/// Why a bot could not do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
	/// The person has the page.
	Taken,
	/// Only the person pays, sends and signs in.
	Theirs,
	/// The page waits for an answer that the person gives.
	Waits,
	/// What it looked at is no longer there.
	Gone,
	/// Something of the page is over it.
	Covered,
	NotAPage,
	/// The browser doesn't answer.
	Broken,
}

/// The page as a bot sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
	pub address: String,
	pub title: String,
	/// What it says from top to bottom. What can be touched has its number before: `[3] button "Go"`.
	pub text: String,
	/// The page tried to send something and was stopped, for only the person does that.
	pub stopped: bool,
}

/// What is on screen in PNG, one pixel for each of the page, with what only the person writes painted
/// over.
pub type Shot = Vec<u8>;

/// What the bot touched last, to show it over the page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
	pub at: Spot,
	pub place: Area,
	/// Of its corners.
	pub radius: f64,
}

/// The hands of a bot on a page. Each thing waits for the browser, so never in the thread of the
/// window or of the engine.
#[derive(Clone, Debug)]
pub struct Reins {
	page: Arc<Page>,
}

const WAIT: Duration = Duration::from_secs(10);
const SCRIPT: &str = include_str!("control.js");

impl Page {
	pub fn reins(self: &Arc<Self>) -> Reins {
		Reins { page: self.clone() }
	}
}

impl Reins {
	/// What the page says.
	pub fn look(&self) -> Result<Look, Refusal> {
		let turn = self.turn()?;
		let found = self.ask(turn, "astreoBot.look()")?;
		self.seen(&found, turn)
	}

	/// The same, and how it looks.
	pub fn look_well(&self) -> Result<(Look, Shot), Refusal> {
		let turn = self.turn()?;
		let (after, picture) = self.shoot(turn)?;
		Ok((self.seen(&after, turn)?, picture))
	}

	/// How it looks, to be kept and shown. Nothing of a page where a secret is typed, which could
	/// show outside its field.
	pub fn picture(&self) -> Result<Option<Shot>, Refusal> {
		let turn = self.turn()?;
		if self.ask(turn, "astreoBot.typed()")? != false {
			return Ok(None);
		}
		let (_, picture) = self.shoot(turn)?;
		// It may have been typed while it was drawn.
		let typed = self.ask(turn, "astreoBot.typed()")? != false;
		self.page.bot_turn(Some(turn))?;
		Ok((!typed).then_some(picture))
	}

	/// What there is on screen and its picture, with what only the person writes painted over.
	fn shoot(&self, turn: u64) -> Result<(Value, Shot), Refusal> {
		let found = self.ask(turn, "astreoBot.look()")?;
		let picture = self.page.photo(None).ok_or(Refusal::Broken)?;
		// The page may have moved while it was drawn.
		let after = self.ask(turn, "astreoBot.look()")?;
		let covered = [&found, &after].into_iter().flat_map(|found| {
			let covered = found["covered"].as_array().into_iter().flatten();
			covered.filter_map(area)
		});
		let scale = f64::from(self.page.scale());
		let picture = cover(&picture, covered, scale).ok_or(Refusal::Broken)?;
		// The person may have taken it meanwhile, and then this is theirs.
		self.page.bot_turn(Some(turn))?;
		Ok((after, picture))
	}

	fn seen(&self, found: &Value, turn: u64) -> Result<Look, Refusal> {
		let said = |name: &str| found[name].as_str().unwrap_or_default().to_owned();
		let look = Look {
			address: self.page.sight().address,
			title: said("title"),
			text: said("text"),
			stopped: self.page.take_stopped(),
		};
		self.page.bot_turn(Some(turn))?;
		Ok(look)
	}

	pub fn go(&self, address: &str) -> Result<(), Refusal> {
		let turn = self.turn()?;
		self.page
			.as_bot(turn, |page| page.go(address))?
			.map_err(|_| Refusal::NotAPage)
	}

	pub fn back(&self) -> Result<(), Refusal> {
		let turn = self.turn()?;
		self.page.as_bot(turn, |page| page.back())
	}

	/// Presses what had that number in the last look.
	pub fn press(&self, part: usize) -> Result<(), Refusal> {
		let turn = self.turn()?;
		self.press_at(turn, part, false).map(drop)
	}

	/// Writes in a field, instead of what it had. With `enter`, it ends with that key.
	pub fn write(&self, part: usize, text: &str, enter: bool) -> Result<(), Refusal> {
		let turn = self.turn()?;
		let heard = self.press_at(turn, part, enter)?;
		// What is asked of the page can get to it before what was pressed.
		heard.recv_timeout(WAIT).map_err(|_| Refusal::Broken)?;
		if self.ask(turn, &format!("astreoBot.clear({part})"))? != true {
			return Err(Refusal::Gone);
		}
		// What it writes is never a key: with one, a line break would send the form.
		let text = text.to_owned();
		self.page.as_bot(turn, |page| page.act(Input::Text(text)))?;
		if enter {
			// The page may have changed the form when it was written in.
			self.reach(turn, part, true)?;
			let key = Key {
				name: "enter".into(),
				..Key::default()
			};
			self.page.as_bot(turn, |page| page.press_key(key))?;
		}
		Ok(())
	}

	/// Chooses an option of a list by what it says.
	pub fn choose(&self, part: usize, option: &str) -> Result<(), Refusal> {
		let turn = self.turn()?;
		self.reach(turn, part, false)?;
		let script = format!("astreoBot.choose({part}, {})", Value::from(option));
		match self.ask(turn, &script)? {
			Value::Bool(true) => Ok(()),
			_ => Err(Refusal::Gone),
		}
	}

	/// Moves the page so many screens down, or up.
	pub fn scroll(&self, down: f64) -> Result<(), Refusal> {
		let turn = self.turn()?;
		let script = format!("scrollBy({{top: innerHeight * {down}, behavior: 'instant'}})");
		self.ask(turn, &script)?;
		self.page.touched_by_bot(turn, None)
	}

	fn turn(&self) -> Result<u64, Refusal> {
		let turn = self.page.bot_turn(None)?;
		if self.page.sight().asks.is_some() {
			return Err(Refusal::Waits);
		}
		Ok(turn)
	}

	/// It gives what tells that the page has heard it.
	fn press_at(&self, turn: u64, part: usize, sending: bool) -> Result<Receiver<()>, Refusal> {
		let touch = self.reach(turn, part, sending)?;
		self.page.touched_by_bot(turn, Some(touch))?;
		let (at, button, modifiers) = (touch.at, MouseButton::Left, Modifiers::default());
		let (tell, heard) = mpsc::sync_channel(1);
		// All at once, for the person never to find a button held.
		self.page.as_bot(turn, |page| {
			page.act(Input::Move {
				at,
				held: None,
				modifiers,
			});
			page.act(Input::Press {
				at,
				button,
				clicks: 1,
				modifiers,
			});
			page.release(at, button, 1, modifiers, move |_| {
				let _ = tell.send(());
			});
		})?;
		Ok(heard)
	}

	fn reach(&self, turn: u64, part: usize, sending: bool) -> Result<Touch, Refusal> {
		let found = self.ask(turn, &format!("astreoBot.reach({part}, {sending})"))?;
		match found["no"].as_str() {
			Some("theirs") => return Err(Refusal::Theirs),
			Some("covered") => return Err(Refusal::Covered),
			Some(_) => return Err(Refusal::Gone),
			None => {}
		}
		let spot = |name: &str| found["spot"][name].as_f64().ok_or(Refusal::Gone);
		Ok(Touch {
			at: Spot {
				x: spot("x")?,
				y: spot("y")?,
			},
			place: area(&found["place"]).ok_or(Refusal::Gone)?,
			radius: found["radius"].as_f64().unwrap_or_default(),
		})
	}

	fn ask(&self, turn: u64, script: &str) -> Result<Value, Refusal> {
		let (tell, told) = mpsc::sync_channel(1);
		let script = format!("globalThis.astreoBot || {SCRIPT}\n;{script}");
		self.page.as_bot(turn, |page| {
			page.in_page(script, move |found| {
				let _ = tell.send(found);
			});
		})?;
		let found = told.recv_timeout(WAIT);
		self.page.bot_turn(Some(turn))?;
		found
			.map_err(|_| Refusal::Broken)?
			.map_err(|_| Refusal::Gone)
	}
}

/// Paints over those parts of a picture.
fn cover(picture: &[u8], parts: impl Iterator<Item = Area>, scale: f64) -> Option<Vec<u8>> {
	const COLOR: [u8; 4] = [120, 120, 120, 255];
	let mut frame = frame::png(picture)?;
	let (width, height) = (frame.width as usize, frame.height as usize);
	for part in parts {
		// The cast of an f64 stays inside what fits.
		let from = |place: f64, most: usize| ((place * scale).floor() as usize).min(most);
		let to = |place: f64, most: usize| ((place * scale).ceil() as usize).min(most);
		let columns = from(part.x, width) * 4..to(part.x + part.width, width) * 4;
		for row in from(part.y, height)..to(part.y + part.height, height) {
			let row = &mut frame.pixels[row * width * 4..][..width * 4];
			for pixel in row[columns.clone()].as_chunks_mut::<4>().0 {
				*pixel = COLOR;
			}
		}
	}
	frame::to_png(&frame::reduced(&frame, scale.round() as usize))
}
