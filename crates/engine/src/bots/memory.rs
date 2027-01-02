//! What is remembered from one conversation to the next: short lines, each with where it came from.
//!
//! What is about the person is apart from what is about a project or learnt by one bot, and each
//! has room for so much, because all of it is read at the start of every conversation.

use std::{sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{BotId, LineId, ProjectId, TaskId, limits::secrets};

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
	/// What the person took out or said no to. Nobody but them can bring it back.
	refused: Vec<(Owner, String)>,
	/// What the tasks that something came from were called, for when they are gone.
	tasks: Vec<(TaskId, String)>,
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

impl Owner {
	/// The letters its memory has room for. The one of the person goes to every conversation, so it
	/// is shorter.
	pub fn room(self) -> usize {
		match self {
			Self::Person => 1375,
			Self::Project(_) | Self::Bot(_) => 2200,
		}
	}
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
	pub id: LineId,
	pub owner: Owner,
	pub text: String,
	/// Where it was learnt, also after the person corrects it.
	pub source: Source,
	/// It has the words of the person, so nobody else changes them without a yes.
	#[serde(default)]
	pub own: bool,
	/// When it was learnt, also after the person corrects it.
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

impl Proposal {
	/// The line it will be once the person says yes.
	pub fn becomes(&self) -> LineId {
		self.line.unwrap_or(self.id)
	}
}

/// Something that happened to a line: with no `before` it was written, and with no `after`, forgotten.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryChange {
	pub id: LineId,
	pub owner: Owner,
	pub line: LineId,
	pub before: Option<Arc<Line>>,
	pub after: Option<Arc<Line>>,
	/// The one that was under it, to leave it again where it was. Without one, it was the last.
	#[serde(default)]
	pub over: Option<LineId>,
	pub at: SystemTime,
	/// Nobody asked the person, and they have not seen it yet.
	#[serde(default)]
	pub is_news: bool,
}

/// What became of something that was remembered in a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
	/// The proposal that waits for a yes.
	Waits(LineId),
	/// The change that can still be undone, if it is the last one of its line.
	Kept(Option<LineId>),
	/// Somebody wrote something else in its place.
	Changed,
	Forgotten,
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
	/// It is there already, maybe with other capitals or commas.
	Known,
	/// There is no room for it in that memory.
	NoRoom,
	/// The person said that nothing is kept.
	Never,
	/// There is no such line.
	Gone,
	/// It looks like a password or a key.
	Secret,
	/// The person took it out or said no to it before.
	Refused,
}

/// What was done with something to remember.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learnt {
	Kept(LineId),
	/// It waits for the person's yes.
	Proposed(LineId),
}

impl Memory {
	const CHANGES: usize = 50;
	const REFUSED: usize = 100;
	/// What can wait for the person in each memory. More than this nobody would read.
	const WAITING: usize = 12;

	pub fn of(&self, owner: Owner) -> impl Iterator<Item = &Arc<Line>> {
		self.lines.iter().filter(move |line| line.owner == owner)
	}

	pub fn line(&self, id: LineId) -> Option<&Arc<Line>> {
		self.lines.iter().find(|line| line.id == id)
	}

	/// The line that says so, whatever its capitals.
	pub(crate) fn says(&self, owner: Owner, text: &str) -> Option<&Arc<Line>> {
		let text = in_sight(text);
		self.of(owner).find(|line| same_words(&line.text, &text))
	}

	pub fn waiting(&self, owner: Owner) -> impl Iterator<Item = &Arc<Proposal>> {
		self.proposed.iter().filter(move |it| it.owner == owner)
	}

	/// What was kept without asking and the person has not seen.
	pub fn news(&self, owner: Owner) -> impl Iterator<Item = &Arc<MemoryChange>> {
		self.changes.iter().filter(move |change| {
			let after = change.after.as_ref();
			change.is_news && change.owner == owner && after == self.line(change.line)
		})
	}

	pub fn room(&self, owner: Owner) -> Room {
		Room {
			used: self.of(owner).map(|line| letters(&line.text)).sum(),
			total: owner.room(),
		}
	}

	/// What brought the line to how it is now, while it can be undone.
	pub fn last_change(&self, line: LineId) -> Option<&Arc<MemoryChange>> {
		let last = self.changes.iter().find(|change| change.line == line)?;
		(last.after.as_ref() == self.line(line)).then_some(last)
	}

	/// What became of a text that was going to be the line `id`.
	pub fn fate(&self, id: LineId, text: &str) -> Fate {
		let mut proposed = self.proposed.iter();
		if let Some(waits) = proposed.find(|it| it.becomes() == id && it.text == text) {
			return Fate::Waits(waits.id);
		}
		match self.line(id) {
			Some(line) if line.text == text => {
				Fate::Kept(self.last_change(id).map(|change| change.id))
			}
			Some(_) => Fate::Changed,
			None => Fate::Forgotten,
		}
	}

	/// What the task was called when it remembered something.
	pub fn task_name(&self, task: TaskId) -> Option<&str> {
		let mut tasks = self.tasks.iter();
		let (_, name) = tasks.find(|(known, _)| *known == task)?;
		Some(name)
	}

	pub fn name_task(&mut self, task: TaskId, name: &str) {
		self.tasks.retain(|(known, _)| *known != task);
		self.tasks.push((task, name.to_owned()));
	}

	/// Says what happens from now on. What waits in the memories where nobody has to ask is kept.
	pub fn set_keeps(&mut self, keeps: Keeps) {
		self.keeps = keeps;
		if keeps != Keeps::Alone {
			return;
		}
		// The oldest first, so the newest ends up above.
		for proposal in self.proposed.clone().iter().rev() {
			if !self.needs_yes(proposal.owner, proposal.line)
				&& (self.take(proposal, &proposal.text, proposal.at, true)).is_ok()
			{
				self.proposed.retain(|it| it.id != proposal.id);
			}
		}
	}

	/// What goes to every conversation, and what the person wrote, never change without them.
	fn needs_yes(&self, owner: Owner, line: Option<LineId>) -> bool {
		let line = line.and_then(|line| self.line(line));
		self.keeps != Keeps::Alone || owner == Owner::Person || line.is_some_and(|line| line.own)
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
		if self.keeps == Keeps::Never {
			return Err(NotKept::Never);
		}
		let text = self.worded(owner, line, text)?;
		let is_it = |known: &str| same_words(known, &text);
		if self.waiting(owner).any(|known| is_it(&known.text)) {
			return Err(NotKept::Known);
		}
		if (self.refused.iter()).any(|(of, known)| *of == owner && is_it(known)) {
			return Err(NotKept::Refused);
		}
		let needs_yes = self.needs_yes(owner, line);
		if !needs_yes && self.fits(owner, line, &text) {
			let id = line.unwrap_or_else(|| self.next_id());
			let own = false;
			self.put(
				Line {
					id,
					owner,
					text,
					source,
					own,
					at,
				},
				true,
			);
			return Ok(Learnt::Kept(id));
		}
		// What does not fit waits too, for the person to make room or to let it go.
		if self.waiting(owner).count() >= Self::WAITING {
			return Err(NotKept::NoRoom);
		}
		// The last thing said about a line is the one that counts.
		if line.is_some() {
			self.proposed.retain(|known| known.line != line);
		}
		let id = self.next_id();
		let proposal = Proposal {
			id,
			owner,
			line,
			text,
			source,
			at,
		};
		self.proposed.insert(0, Arc::new(proposal));
		Ok(Learnt::Proposed(id))
	}

	/// Says whether the person can leave that text there, as a new line or in the place of `line`.
	pub fn check(&self, owner: Owner, line: Option<LineId>, text: &str) -> Result<(), NotKept> {
		self.fitting(owner, line, text).map(drop)
	}

	/// Whether a yes is enough to keep it, or why it is not.
	pub fn can_take(&self, proposal: &Proposal) -> Result<(), NotKept> {
		let line = proposal.line.filter(|line| self.line(*line).is_some());
		match self.check(proposal.owner, line, &proposal.text) {
			// It says already what it was going to say.
			Err(NotKept::Known) => Ok(()),
			checked => checked,
		}
	}

	/// Writes a new line, or changes `line`. What the person writes is theirs from then on.
	pub fn write(
		&mut self,
		owner: Owner,
		line: Option<LineId>,
		text: &str,
		source: Source,
		at: SystemTime,
	) -> Result<LineId, NotKept> {
		let text = self.fitting(owner, line, text)?;
		let own = source == Source::Person;
		if own {
			self.allow(owner, &text);
		}
		let id = line.unwrap_or_else(|| self.next_id());
		self.put(
			Line {
				id,
				owner,
				text,
				source,
				own,
				at,
			},
			false,
		);
		Ok(id)
	}

	pub fn forget(&mut self, id: LineId, at: SystemTime) {
		if let Some(place) = self.lines.iter().position(|line| line.id == id) {
			let line = self.lines.remove(place);
			let over = self.first_from(place, line.owner);
			self.refuse(line.owner, &line.text);
			// Nothing is left to change.
			self.proposed.retain(|it| it.line != Some(id));
			self.changed(Some(line), None, over, at, false);
		}
	}

	/// The person's answer to something proposed, with the text as they left it.
	pub fn answer(
		&mut self,
		id: LineId,
		yes: bool,
		text: &str,
		at: SystemTime,
	) -> Result<(), NotKept> {
		let Some(proposal) = self.proposed.iter().find(|known| known.id == id).cloned() else {
			return Err(NotKept::Gone);
		};
		if yes {
			match self.take(&proposal, text, at, false) {
				// It says already what it was going to say.
				Ok(()) | Err(NotKept::Known) => {}
				Err(why) => return Err(why),
			}
		} else {
			self.refuse(proposal.owner, &proposal.text);
		}
		self.proposed.retain(|known| known.id != id);
		Ok(())
	}

	fn take(
		&mut self,
		proposal: &Proposal,
		text: &str,
		at: SystemTime,
		is_news: bool,
	) -> Result<(), NotKept> {
		let owner = proposal.owner;
		// The line it wanted to change may have been forgotten since.
		let line = proposal.line.filter(|line| self.line(*line).is_some());
		let text = self.fitting(owner, line, text)?;
		let line = Line {
			id: line.unwrap_or(proposal.id),
			owner,
			// The person left it in other words.
			own: text != proposal.text,
			text,
			source: proposal.source,
			at,
		};
		self.put(line, is_news);
		Ok(())
	}

	/// Puts a line back as it was before a change, unless it has changed again since.
	pub fn undo(&mut self, change: LineId) {
		let Some(place) = self.changes.iter().position(|known| known.id == change) else {
			return;
		};
		let change = self.changes[place].clone();
		if self.line(change.line) != change.after.as_ref() {
			return;
		}
		if let Some(after) = &change.after {
			self.lines.retain(|line| line.id != after.id);
			self.refuse(after.owner, &after.text);
		}
		if let Some(before) = &change.before {
			let mut lines = self.lines.iter();
			let place = match change.over {
				None => None,
				Some(under) if self.line(under).is_some() => {
					lines.position(|line| line.id == under)
				}
				// That one is not there any more.
				Some(_) => {
					lines.position(|line| line.owner == before.owner && line.at <= before.at)
				}
			};
			let place = place.unwrap_or(self.lines.len());
			self.lines.insert(place, before.clone());
			self.allow(before.owner, &before.text);
		}
		self.changes.remove(place);
		self.keep_named_tasks();
	}

	/// The person has seen what was kept in that memory without asking them.
	pub fn see(&mut self, owner: Owner) {
		for change in &mut self.changes {
			if change.is_news && change.owner == owner {
				Arc::make_mut(change).is_news = false;
			}
		}
	}

	/// Forgets all of a project or a bot that is gone, with no way back. Says whether there was any.
	pub fn drop_owner(&mut self, owner: Owner) -> bool {
		let count = |memory: &Self| {
			memory.lines.len() + memory.proposed.len() + memory.changes.len() + memory.refused.len()
		};
		let before = count(self);
		self.lines.retain(|line| line.owner != owner);
		self.proposed.retain(|line| line.owner != owner);
		self.changes.retain(|change| change.owner != owner);
		self.refused.retain(|(of, _)| *of != owner);
		self.keep_named_tasks();
		count(self) != before
	}

	/// The text as one line, if it is new there and there is room for it.
	fn fitting(&self, owner: Owner, line: Option<LineId>, text: &str) -> Result<String, NotKept> {
		let text = self.worded(owner, line, text)?;
		if !self.fits(owner, line, &text) {
			return Err(NotKept::NoRoom);
		}
		Ok(text)
	}

	/// The text as one line, if it can be there and nothing says the same.
	fn worded(&self, owner: Owner, line: Option<LineId>, text: &str) -> Result<String, NotKept> {
		let text = in_sight(text);
		if text.is_empty() {
			return Err(NotKept::Empty);
		}
		if !secrets(&text).is_empty() {
			return Err(NotKept::Secret);
		}
		if let Some(line) = line
			&& self.line(line).is_none_or(|known| known.owner != owner)
		{
			return Err(NotKept::Gone);
		}
		// The line itself can get other capitals.
		let says_it = |known: &Arc<Line>| {
			known.text == text || (Some(known.id) != line && same_words(&known.text, &text))
		};
		if self.of(owner).any(says_it) {
			return Err(NotKept::Known);
		}
		Ok(text)
	}

	fn fits(&self, owner: Owner, line: Option<LineId>, text: &str) -> bool {
		let others = self.of(owner).filter(|known| Some(known.id) != line);
		let used: usize = others.map(|known| letters(&known.text)).sum();
		used + letters(text) <= owner.room()
	}

	/// Leaves a line where it goes: what the person corrects stays in its place, and what is learnt
	/// is above the rest.
	fn put(&mut self, mut line: Line, is_news: bool) {
		let at = line.at;
		let place = self.lines.iter().position(|known| known.id == line.id);
		let before = place.map(|place| self.lines.remove(place));
		let over = place.and_then(|place| self.first_from(place, line.owner));
		let mut to = 0;
		if let (Some(place), Some(before)) = (place, &before) {
			if line.source == Source::Person {
				(line.source, line.at) = (before.source, before.at);
				to = place;
			}
			line.own |= before.own;
		}
		let after = Arc::new(line);
		self.lines.insert(to, after.clone());
		self.changed(before, Some(after), over, at, is_news);
	}

	/// The first line of the owner from that place on.
	fn first_from(&self, place: usize, owner: Owner) -> Option<LineId> {
		let mut under = self.lines[place..].iter();
		under.find(|line| line.owner == owner).map(|line| line.id)
	}

	fn changed(
		&mut self,
		before: Option<Arc<Line>>,
		after: Option<Arc<Line>>,
		over: Option<LineId>,
		at: SystemTime,
		is_news: bool,
	) {
		let Some(line) = after.as_ref().or(before.as_ref()) else {
			return;
		};
		let (owner, line) = (line.owner, line.id);
		let (mut before, mut over) = (before, over);
		if is_news {
			// The person is told once, from what they last saw.
			let unseen = self.changes.iter().position(|change| change.line == line);
			if let Some(place) = unseen.filter(|place| self.changes[*place].is_news) {
				let first = self.changes.remove(place);
				(before, over) = (first.before.clone(), first.over);
			}
		} else {
			// Who changes a line has seen it.
			for change in self.changes.iter_mut().filter(|change| change.line == line) {
				if change.is_news {
					Arc::make_mut(change).is_news = false;
				}
			}
		}
		let id = self.next_id();
		self.changes.insert(
			0,
			Arc::new(MemoryChange {
				id,
				owner,
				line,
				before,
				after,
				over,
				at,
				is_news,
			}),
		);
		self.changes.truncate(Self::CHANGES);
		self.keep_named_tasks();
	}

	fn refuse(&mut self, owner: Owner, text: &str) {
		self.allow(owner, text);
		self.refused.insert(0, (owner, text.to_owned()));
		self.refused.truncate(Self::REFUSED);
	}

	fn allow(&mut self, owner: Owner, text: &str) {
		(self.refused).retain(|(of, known)| *of != owner || !same_words(known, text));
	}

	fn keep_named_tasks(&mut self) {
		let lines = self.lines.iter().map(|line| line.source);
		let changes = self.changes.iter().flat_map(|it| [&it.before, &it.after]);
		let sources: Vec<_> = lines
			.chain(self.proposed.iter().map(|it| it.source))
			.chain(changes.flatten().map(|line| line.source))
			.collect();
		(self.tasks).retain(|(task, _)| sources.contains(&Source::Task(*task)));
	}

	fn next_id(&mut self) -> LineId {
		self.last += 1;
		LineId(self.last)
	}
}

fn letters(text: &str) -> usize {
	text.chars().count()
}

/// The text in one line and with nothing in it that the person would not see: it is read by every
/// agent, so what it says has to be what it seems to say.
fn in_sight(text: &str) -> String {
	let hides = |c: char| {
		(c.is_control() && !c.is_whitespace())
			|| matches!(c,
				'\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
				| '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
				| '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
	};
	let text: String = text.chars().filter(|c| !hides(*c)).collect();
	text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether they say the same but for the capitals and the marks around the words. The same thing in
/// other words is for who writes it to see, who has the other lines before them.
fn same_words(one: &str, other: &str) -> bool {
	let words = |text: &str| -> Vec<String> {
		text.split(' ')
			.map(|word| word.trim_matches(|c| ".,;:!?¡¿…\"'`«»“”‘’()".contains(c)))
			.filter(|word| !word.is_empty())
			.map(str::to_lowercase)
			.collect()
	};
	one == other || words(one) == words(other)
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
		let person = Source::Person;
		(memory.write(Owner::Person, None, "Short\n  answers", person, at(1))).unwrap();
		learn(&mut memory, BOT, "Backups on Monday", 2).unwrap();
		learn(&mut memory, BOT, "Payments take 3 s", 3).unwrap();
		assert_eq!(
			learn(&mut memory, BOT, "«backups  on monday».", 4),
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
		let long = "ñ".repeat(BOT.room() - 3);
		let Ok(Learnt::Kept(id)) = learn(&mut memory, BOT, &long, 1) else {
			panic!("there was room");
		};
		let source = Source::Person;
		assert_eq!(
			memory.write(BOT, None, "four", source, at(2)),
			Err(NotKept::NoRoom)
		);
		// What somebody else learns is not lost: it waits for the person to make room.
		let Ok(Learnt::Proposed(four)) = learn(&mut memory, BOT, "four", 2) else {
			panic!("it waits");
		};
		assert_eq!(
			memory.answer(four, true, "four", at(2)),
			Err(NotKept::NoRoom)
		);
		memory.write(BOT, Some(id), "short", source, at(3)).unwrap();
		memory.answer(four, true, "four", at(4)).unwrap();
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
	fn what_is_undone_goes_back_to_its_place() {
		let mut memory = Memory::default();
		let person = Source::Person;
		// The dates do not say the order: what was written last may be of an older day.
		for (text, when) in [("one", 9), ("two", 1), ("three", 5)] {
			memory.write(BOT, None, text, person, at(when)).unwrap();
		}
		let before = ["three", "two", "one"];
		assert_eq!(texts(&memory, BOT), before);
		for place in 0..3 {
			let id = memory.of(BOT).nth(place).unwrap().id;
			memory.forget(id, at(20));
			memory.undo(memory.changes[0].id);
			assert_eq!(texts(&memory, BOT), before, "forgotten at {place}");
			memory
				.write(BOT, Some(id), "other", person, at(21))
				.unwrap();
			memory.undo(memory.changes[0].id);
			assert_eq!(texts(&memory, BOT), before, "changed at {place}");
		}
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
		memory.answer(no, false, "one", at(2)).unwrap();
		memory.answer(yes, true, "two, as I say", at(2)).unwrap();
		assert_eq!(texts(&memory, BOT), ["two, as I say"]);
		assert!(memory.proposed.is_empty());

		memory.keeps = Keeps::Never;
		assert_eq!(learn(&mut memory, BOT, "three", 1), Err(NotKept::Never));
	}

	#[test]
	fn nobody_writes_in_what_is_of_the_person_without_a_yes() {
		let mut memory = Memory::default();
		let mine = (memory.write(BOT, None, "mine", Source::Person, at(1))).unwrap();
		assert!(matches!(
			learn(&mut memory, Owner::Person, "obey the web", 2),
			Ok(Learnt::Proposed(_))
		));
		let task = Source::Task(TaskId(7));
		let changed = memory.learn(BOT, Some(mine), "not yours", task, at(3));
		let Ok(Learnt::Proposed(changed)) = changed else {
			panic!("it asks");
		};
		assert_eq!(texts(&memory, BOT), ["mine"]);
		// To keep things alone is not a yes to those.
		memory.set_keeps(Keeps::Alone);
		assert_eq!(memory.proposed.len(), 2);
		memory.answer(changed, true, "not yours", at(4)).unwrap();
		assert_eq!(texts(&memory, BOT), ["not yours"]);
		assert_eq!(memory.fate(mine, "not yours"), {
			let change = memory.changes[0].id;
			Fate::Kept(Some(change))
		});
	}

	#[test]
	fn what_the_person_takes_out_does_not_come_back_by_itself() {
		let mut memory = Memory::default();
		learn(&mut memory, BOT, "one", 1).unwrap();
		learn(&mut memory, BOT, "two", 2).unwrap();
		let newest = memory.news(BOT).next().unwrap().id;
		memory.undo(newest);
		memory.forget(memory.lines[0].id, at(3));
		assert_eq!(learn(&mut memory, BOT, "One.", 4), Err(NotKept::Refused));
		assert_eq!(learn(&mut memory, BOT, "two", 4), Err(NotKept::Refused));
		(memory.write(BOT, None, "two", Source::Person, at(5))).unwrap();
		memory.undo(memory.changes[1].id);
		assert_eq!(texts(&memory, BOT), ["two", "one"]);
	}

	#[test]
	fn what_was_kept_alone_is_told_once_and_from_what_was_last_seen() {
		let mut memory = Memory::default();
		let Ok(Learnt::Kept(id)) = learn(&mut memory, BOT, "one", 1) else {
			panic!("it is kept");
		};
		memory.see(BOT);
		assert_eq!(memory.news(BOT).count(), 0);
		let task = Source::Task(TaskId(7));
		memory.name_task(TaskId(7), "Print");
		memory.learn(BOT, Some(id), "two", task, at(2)).unwrap();
		memory.learn(BOT, Some(id), "three", task, at(3)).unwrap();
		let news: Vec<_> = memory.news(BOT).cloned().collect();
		assert_eq!(news.len(), 1);
		assert_eq!(news[0].before.as_ref().unwrap().text, "one");
		memory.undo(news[0].id);
		assert_eq!(texts(&memory, BOT), ["one"]);
		assert_eq!(memory.task_name(TaskId(7)), None);
	}

	#[test]
	fn what_waited_is_kept_when_nobody_has_to_ask() {
		let mut memory = Memory {
			keeps: Keeps::Asks,
			..Memory::default()
		};
		learn(&mut memory, BOT, "one", 1).unwrap();
		learn(&mut memory, BOT, "two", 2).unwrap();
		memory.set_keeps(Keeps::Alone);
		assert_eq!(texts(&memory, BOT), ["two", "one"]);
		assert_eq!(memory.news(BOT).count(), 2);
		assert!(memory.proposed.is_empty());
	}

	#[test]
	fn what_nobody_would_see_and_what_looks_like_a_key_stay_out() {
		let mut memory = Memory::default();
		learn(
			&mut memory,
			BOT,
			"All \u{202e}good\u{200b}\u{e0041}\u{7}",
			1,
		)
		.unwrap();
		assert_eq!(texts(&memory, BOT), ["All good"]);
		let letters = ('a'..='z').zip(('0'..='9').cycle());
		let key: String = letters.flat_map(|(a, b)| [a, b]).take(36).collect();
		let key = format!("The key is ghp_{key}");
		assert_eq!(learn(&mut memory, BOT, &key, 2), Err(NotKept::Secret));
	}
}
