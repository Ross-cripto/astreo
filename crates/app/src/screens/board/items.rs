//! What goes in each column and in the list, and when.

use std::{sync::Arc, time::SystemTime};

use astreo_engine::{BotTask, Card, ProjectId, Task, TaskId, TaskState, agent::Now, places};
use gpui::{App, ListState};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

use crate::{
	AppState,
	text::{board as words, common},
};

/// What can be in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
	Task(TaskId),
	Bot(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
	YourTurn,
	Working,
	Done,
	Bots,
	Sent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
	/// Only in the list, where the sections go one after another.
	Section(Section),
	Paused,
	/// `more` when not every closed task is listed.
	Closed {
		more: bool,
	},
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
	Head(Heading),
	Task {
		task: Arc<Task>,
		card: Arc<Card>,
		closed: Option<SystemTime>,
		/// It wants to run and there is no place for it.
		waits: bool,
	},
	Bot {
		at: usize,
		task: Arc<BotTask>,
	},
}

impl Item {
	pub fn key(&self) -> Option<Key> {
		match self {
			Self::Head(_) => None,
			Self::Task { task, .. } => Some(Key::Task(task.id)),
			Self::Bot { at, .. } => Some(Key::Bot(*at)),
		}
	}
}

/// A virtual list and what is in it.
pub struct Column {
	pub items: Vec<Item>,
	pub list: ListState,
}

impl Column {
	/// Takes new items, measuring again only those that changed, so the scroll stays.
	pub fn set(&mut self, items: Vec<Item>) {
		let same = |pair: &(&Item, &Item)| pair.0 == pair.1;
		let start = self.items.iter().zip(&items).take_while(same).count();
		let end = self.items[start..]
			.iter()
			.rev()
			.zip(items[start..].iter().rev())
			.take_while(same)
			.count();
		self.list
			.splice(start..self.items.len() - end, items.len() - end - start);
		self.items = items;
	}

	pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
		self.items.iter().filter_map(Item::key)
	}

	/// The count of its heading: what comes before the first subsection.
	pub fn count(&self) -> usize {
		self.items
			.iter()
			.take_while(|item| !matches!(item, Item::Head(_)))
			.count()
	}
}

pub struct Built {
	pub columns: [Vec<Item>; 4],
	pub rows: Vec<Item>,
}

/// The closed tasks listed until the person asks for all.
const FEW: usize = 2;

pub fn build(state: &AppState, project: Option<ProjectId>, all_closed: bool) -> Built {
	let queued = places(&state.world, state.settings.tasks_at_once).waiting;
	let [mut turn, mut working, mut paused, mut done, mut sent] = [const { Vec::new() }; 5];
	let shown = |id: ProjectId| project.is_none_or(|only| only == id);
	for task in state.world.tasks().filter(|task| shown(task.project)) {
		let column = match task.state {
			TaskState::Waiting(_) => &mut turn,
			TaskState::Working { .. } => &mut working,
			TaskState::Paused => &mut paused,
			TaskState::Done => &mut done,
			TaskState::Sent => &mut sent,
		};
		column.push(Item::Task {
			task: task.clone(),
			card: state.board.cards.get(&task.id).cloned().unwrap_or_default(),
			closed: None,
			// One that was there when the person spoke to it goes on, even if there are too many.
			waits: queued.contains(&task.id) && matches!(state.desk(task.id).now, Now::Gone { .. }),
		});
	}
	let closed: Vec<Item> = state
		.board
		.closed
		.iter()
		.filter(|closed| shown(closed.task.project))
		.map(|closed| Item::Task {
			task: closed.task.clone(),
			card: closed.card.clone(),
			closed: Some(closed.at),
			waits: false,
		})
		.collect();
	let bots: Vec<Item> = state
		.board
		.bot_tasks
		.iter()
		.enumerate()
		.filter(|(_, task)| project.is_none() || task.project == project)
		.map(|(at, task)| Item::Bot {
			at,
			task: Arc::new(task.clone()),
		})
		.collect();

	let mut resting = Vec::new();
	if !paused.is_empty() {
		resting.push(Item::Head(Heading::Paused));
		resting.extend(paused);
	}
	let mut gone = Vec::new();
	if !closed.is_empty() {
		let count = closed.len();
		gone.push(Item::Head(Heading::Closed { more: count > FEW }));
		gone.extend(
			closed
				.into_iter()
				.take(if all_closed { count } else { FEW }),
		);
	}
	let section = |section, items: Vec<Item>| {
		let head = (!items.is_empty()).then_some(Item::Head(Heading::Section(section)));
		head.into_iter().chain(items)
	};
	let rows = section(Section::YourTurn, turn.clone())
		.chain(section(Section::Working, working.clone()))
		.chain(resting.clone())
		.chain(section(Section::Sent, sent))
		.chain(section(Section::Done, done.clone()))
		.chain(gone.clone())
		.chain(section(Section::Bots, bots.clone()))
		.collect();
	working.extend(resting);
	done.extend(gone);
	Built {
		columns: [turn, working, done, bots],
		rows,
	}
}

pub fn name(section: Section, cx: &App) -> &'static str {
	match section {
		Section::YourTurn => words::your_turn(cx),
		Section::Working => words::working(cx),
		Section::Done => words::done(cx),
		Section::Bots => words::bot_tasks(cx),
		Section::Sent => words::sent(cx),
	}
}

fn local(time: SystemTime) -> Option<ZonedDateTime> {
	let time = Timestamp::try_from(time).ok()?;
	Some(time.to_zoned_datetime(TimeZone::system()))
}

/// Days from the date of `now` to that of `at`.
fn days_ahead(at: &ZonedDateTime, now: &ZonedDateTime) -> i32 {
	at.date()
		.since(now.date())
		.map_or(0, |span| span.get_days())
}

/// When a task was closed: as any other time, but a day of this week by its name.
pub fn when_closed(at: SystemTime, now: SystemTime, cx: &App) -> String {
	match (local(at), local(now)) {
		(Some(then), Some(today)) if (-6..=-2).contains(&days_ahead(&then, &today)) => {
			let day = then.weekday().to_monday_zero_offset() as usize;
			words::weekday(day, false, cx).to_owned()
		}
		_ => common::ago(at, now, cx),
	}
}

/// When something is going to be done: «hoy 20:00», «lun 9:00».
pub fn when_next(at: SystemTime, now: SystemTime, cx: &App) -> String {
	let (Some(then), Some(today)) = (local(at), local(now)) else {
		return String::new();
	};
	let time = format!("{}:{:02}", then.hour(), then.minute());
	match days_ahead(&then, &today) {
		..=0 => words::today_at(&time, cx),
		1 => words::tomorrow_at(&time, cx),
		_ => {
			let day = then.weekday().to_monday_zero_offset() as usize;
			format!("{} {time}", words::weekday(day, true, cx))
		}
	}
}

#[cfg(test)]
mod tests {
	use gpui::{ListAlignment, px};

	use super::*;

	fn head(section: Section) -> Item {
		Item::Head(Heading::Section(section))
	}

	#[test]
	fn the_list_stays_as_long_as_its_items() {
		use Section::{Bots, Done, Sent, Working, YourTurn};
		let mut column = Column {
			items: Vec::new(),
			list: ListState::new(0, ListAlignment::Top, px(0.)),
		};
		for sections in [
			&[YourTurn, Working, Done][..],
			&[YourTurn, Bots, Sent, Working, Done],
			// What is taken as the same start must not be taken again as the same end.
			&[YourTurn, YourTurn],
			&[YourTurn, YourTurn, YourTurn],
			&[],
			&[Done],
		] {
			let items: Vec<Item> = sections.iter().copied().map(head).collect();
			column.set(items.clone());
			assert_eq!(column.list.item_count(), items.len());
			assert_eq!(column.items, items);
		}
	}
}
