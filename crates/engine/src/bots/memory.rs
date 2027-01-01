//! What is remembered from one conversation to the next: short lines, each with where it came from.
//!
//! What is about the person is apart from what is about a project or learnt by one bot, and each
//! has room for so much, because all of it is read at the start of every conversation.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{BotId, LineId, ProjectId, TaskId};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
	pub keeps: Keeps,
	/// The newest of each one first.
	pub lines: Vec<Arc<Line>>,
	/// What somebody wants to remember and the person has not seen yet.
	pub proposed: Vec<Arc<Proposal>>,
	/// What was written, changed and forgotten lately, the newest first. Each can be undone.
	pub changes: Vec<Arc<MemoryChange>>,
	last: i64,
}

/// What happens when a bot or an agent wants to remember something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keeps {
	/// It is kept, and the person can undo it.
	#[default]
	Alone,
	/// The person says yes to each.
	Asks,
	/// Nothing new is kept but what the person writes.
	Never,
}

/// Whose memory it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
	Person,
	Project(ProjectId),
	Bot(BotId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
	pub id: LineId,
	pub owner: Owner,
	pub text: String,
	pub source: Source,
	/// When it was written or last changed.
	pub at: SystemTime,
}

/// The conversation something came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
	/// The person wrote it themselves.
	Person,
	Bot(BotId),
	Task(TaskId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
	pub id: LineId,
	pub owner: Owner,
	/// The line it wants to change, or none for a new one.
	pub line: Option<LineId>,
	pub text: String,
	pub source: Source,
	pub at: SystemTime,
}

/// Something that happened to a line: with no `before` it was written, and with no `after`, forgotten.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryChange {
	pub id: LineId,
	pub owner: Owner,
	pub line: LineId,
	pub before: Option<Arc<Line>>,
	pub after: Option<Arc<Line>>,
	pub at: SystemTime,
}

/// In letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
	pub used: usize,
	pub total: usize,
}

impl Room {
	pub fn share(self) -> f32 {
		self.used as f32 / self.total.max(1) as f32
	}
}

/// Why a line was not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
	Empty,
	/// It is there already.
	Known,
	/// There is no room for it in that memory.
	NoRoom,
	/// The person said that nothing is kept.
	Never,
	/// There is no such line.
	Gone,
}

/// What was done with something to remember.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learnt {
	Kept(LineId),
	/// It waits for the person's yes.
	Proposed(LineId),
}

impl Memory {
	/// The letters each one's memory has room for.
	pub const ROOM: usize = 1375;
	const CHANGES: usize = 50;

	pub fn of(&self, owner: Owner) -> impl Iterator<Item = &Arc<Line>> {
		self.lines.iter().filter(move |line| line.owner == owner)
	}

	pub fn line(&self, id: LineId) -> Option<&Arc<Line>> {
		self.lines.iter().find(|line| line.id == id)
	}

	pub fn room(&self, owner: Owner) -> Room {
		Room {
			used: self.of(owner).map(|line| line.text.chars().count()).sum(),
			total: Self::ROOM,
		}
	}

	/// What a bot or an agent wants to remember. `line` is the one it changes.
	pub fn learn(
		&mut self,
		owner: Owner,
		line: Option<LineId>,
		text: &str,
		source: Source,
		at: SystemTime,
	) -> Result<Learnt, NotKept> {
		match self.keeps {
			Keeps::Never => Err(NotKept::Never),
			Keeps::Alone => self.write(owner, line, text, source, at).map(Learnt::Kept),
			Keeps::Asks => {
				let text = self.fitting(owner, line, text)?;
				if self
					.proposed
					.iter()
					.any(|known| known.owner == owner && known.text == text)
				{
					return Err(NotKept::Known);
				}
				let id = self.next_id();
				self.proposed.insert(
					0,
					Arc::new(Proposal {
						id,
						owner,
						line,
						text,
						source,
						at,
					}),
				);
				Ok(Learnt::Proposed(id))
			}
		}
	}

	/// Writes a new line, or changes `line`.
	pub fn write(
		&mut self,
		owner: Owner,
		line: Option<LineId>,
		text: &str,
		source: Source,
		at: SystemTime,
	) -> Result<LineId, NotKept> {
		let text = self.fitting(owner, line, text)?;
		let id = line.unwrap_or_else(|| self.next_id());
		let after = Arc::new(Line {
			id,
			owner,
			text,
			source,
			at,
		});
		let before = match self.lines.iter_mut().find(|known| known.id == id) {
			Some(known) => Some(std::mem::replace(known, after.clone())),
			None => {
				self.lines.insert(0, after.clone());
				None
			}
		};
		self.changed(owner, id, before, Some(after), at);
		Ok(id)
	}

	pub fn forget(&mut self, id: LineId, at: SystemTime) {
		if let Some(place) = self.lines.iter().position(|line| line.id == id) {
			let line = self.lines.remove(place);
			self.changed(line.owner, id, Some(line), None, at);
		}
	}

	/// The person's answer to something proposed, with the text as they left it.
	pub fn answer(&mut self, id: LineId, yes: bool, text: &str) -> Result<(), NotKept> {
		let Some(place) = self.proposed.iter().position(|known| known.id == id) else {
			return Err(NotKept::Gone);
		};
		let proposal = self.proposed[place].clone();
		if yes {
			// The line it wanted to change may have been forgotten since.
			let line = proposal.line.filter(|line| self.line(*line).is_some());
			self.write(proposal.owner, line, text, proposal.source, proposal.at)?;
		}
		self.proposed.remove(place);
		Ok(())
	}

	/// Puts a line back as it was before a change, unless it has changed again since.
	pub fn undo(&mut self, change: LineId) {
		let Some(place) = self.changes.iter().position(|known| known.id == change) else {
			return;
		};
		let change = self.changes[place].clone();
		let now = self.lines.iter().position(|line| line.id == change.line);
		match (&change.before, &change.after, now) {
			(Some(before), Some(after), Some(now)) if self.lines[now] == *after => {
				self.lines[now] = before.clone();
			}
			(None, Some(after), Some(now)) if self.lines[now] == *after => {
				self.lines.remove(now);
			}
			(Some(before), None, None) => {
				let newer = self.lines.iter().take_while(|line| line.at > before.at);
				self.lines.insert(newer.count(), before.clone());
			}
			_ => return,
		}
		self.changes.remove(place);
	}

	/// Forgets all of a project or a bot that is gone, with no way back.
	pub fn drop_owner(&mut self, owner: Owner) {
		self.lines.retain(|line| line.owner != owner);
		self.proposed.retain(|line| line.owner != owner);
		self.changes.retain(|change| change.owner != owner);
	}

	/// The text as one line, if it is new there and there is room for it.
	fn fitting(&self, owner: Owner, line: Option<LineId>, text: &str) -> Result<String, NotKept> {
		let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
		if text.is_empty() {
			return Err(NotKept::Empty);
		}
		if let Some(line) = line
			&& self.line(line).is_none_or(|known| known.owner != owner)
		{
			return Err(NotKept::Gone);
		}
		if self.of(owner).any(|known| known.text == text) {
			return Err(NotKept::Known);
		}
		let others = self.of(owner).filter(|known| Some(known.id) != line);
		let used: usize = others.map(|known| known.text.chars().count()).sum();
		if used + text.chars().count() > Self::ROOM {
			return Err(NotKept::NoRoom);
		}
		Ok(text)
	}

	fn changed(
		&mut self,
		owner: Owner,
		line: LineId,
		before: Option<Arc<Line>>,
		after: Option<Arc<Line>>,
		at: SystemTime,
	) {
		let id = self.next_id();
		self.changes.insert(
			0,
			Arc::new(MemoryChange {
				id,
				owner,
				line,
				before,
				after,
				at,
			}),
		);
		self.changes.truncate(Self::CHANGES);
	}

	fn next_id(&mut self) -> LineId {
		self.last += 1;
		LineId(self.last)
	}
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, UNIX_EPOCH};

	use super::*;

	const BOT: Owner = Owner::Bot(BotId(3));

	fn texts(memory: &Memory, owner: Owner) -> Vec<&str> {
		memory.of(owner).map(|line| line.text.as_str()).collect()
	}

	fn at(seconds: u64) -> SystemTime {
		UNIX_EPOCH + Duration::from_secs(seconds)
	}

	fn learn(memory: &mut Memory, owner: Owner, text: &str, when: u64) -> Result<Learnt, NotKept> {
		memory.learn(owner, None, text, Source::Bot(BotId(3)), at(when))
	}

	#[test]
	fn each_one_has_its_own_lines_once() {
		let mut memory = Memory::default();
		learn(&mut memory, Owner::Person, "Short\n  answers", 1).unwrap();
		learn(&mut memory, BOT, "Backups on Monday", 2).unwrap();
		learn(&mut memory, BOT, "Payments take 3 s", 3).unwrap();
		assert_eq!(
			learn(&mut memory, BOT, "Backups  on Monday", 4),
			Err(NotKept::Known)
		);
		assert_eq!(texts(&memory, Owner::Person), ["Short answers"]);
		assert_eq!(
			texts(&memory, BOT),
			["Payments take 3 s", "Backups on Monday"]
		);
	}

	#[test]
	fn a_line_without_room_is_not_kept_and_changing_one_makes_room() {
		let mut memory = Memory::default();
		let long = "ñ".repeat(Memory::ROOM - 3);
		let Ok(Learnt::Kept(id)) = learn(&mut memory, BOT, &long, 1) else {
			panic!("there was room");
		};
		assert_eq!(learn(&mut memory, BOT, "four", 2), Err(NotKept::NoRoom));
		learn(&mut memory, Owner::Person, "four", 2).unwrap();
		let source = Source::Person;
		memory.write(BOT, Some(id), "short", source, at(3)).unwrap();
		learn(&mut memory, BOT, "four", 4).unwrap();
		assert_eq!(memory.room(BOT).used, 9);
		// Nobody changes a line of another.
		assert_eq!(
			memory.write(Owner::Person, Some(id), "mine", source, at(5)),
			Err(NotKept::Gone)
		);
	}

	#[test]
	fn what_was_done_is_undone_unless_it_changed_again() {
		let mut memory = Memory::default();
		let Ok(Learnt::Kept(id)) = learn(&mut memory, BOT, "one", 1) else {
			panic!("it is kept");
		};
		learn(&mut memory, BOT, "two", 2).unwrap();
		let written = memory.changes[1].id;
		let source = Source::Person;
		memory.write(BOT, Some(id), "uno", source, at(3)).unwrap();
		let changed = memory.changes[0].id;
		memory.undo(written);
		assert_eq!(texts(&memory, BOT), ["two", "uno"]);
		memory.undo(changed);
		assert_eq!(texts(&memory, BOT), ["two", "one"]);
		memory.forget(id, at(4));
		memory.undo(memory.changes[0].id);
		assert_eq!(texts(&memory, BOT), ["two", "one"]);
		memory.undo(written);
		assert_eq!(texts(&memory, BOT), ["two"]);
	}

	#[test]
	fn when_it_asks_nothing_is_kept_without_a_yes() {
		let mut memory = Memory {
			keeps: Keeps::Asks,
			..Memory::default()
		};
		let Ok(Learnt::Proposed(no)) = learn(&mut memory, BOT, "one", 1) else {
			panic!("it asks");
		};
		let Ok(Learnt::Proposed(yes)) = learn(&mut memory, BOT, "two", 1) else {
			panic!("it asks");
		};
		assert_eq!(texts(&memory, BOT), [""; 0]);
		memory.answer(no, false, "one").unwrap();
		memory.answer(yes, true, "two, as I say").unwrap();
		assert_eq!(texts(&memory, BOT), ["two, as I say"]);
		assert!(memory.proposed.is_empty());

		memory.keeps = Keeps::Never;
		assert_eq!(learn(&mut memory, BOT, "three", 1), Err(NotKept::Never));
	}
}
