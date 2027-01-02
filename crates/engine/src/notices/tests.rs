use std::time::SystemTime;

use super::{
	inbox::{About, Fact, Moment, Reason, Ringer, Say},
	*,
};
use crate::{Mark, QuestionId, TaskId, clients::Viewer};

const NOON: &str = "12:00";
const NIGHT: &str = "23:00";

struct Bell {
	ringer: Ringer,
	notices: Notices,
}

impl Bell {
	/// Opened on a world where the tasks `waiting` already wait, and `tasks` more don't.
	fn open(tasks: i64, waiting: &[i64]) -> Self {
		let mut bell = Self {
			ringer: Ringer::default(),
			notices: Notices::default(),
		};
		let facts: Vec<_> = (1..=tasks)
			.map(|id| (id, waiting.contains(&id).then_some(Reason::Ready)))
			.collect();
		bell.hear(NOON, &facts);
		bell
	}

	fn hear(&mut self, at: &str, tasks: &[(i64, Option<Reason>)]) {
		let facts: Vec<_> = tasks
			.iter()
			.map(|&(id, reason)| Fact {
				about: About::Task(TaskId(id)),
				reason,
				counts: reason.is_some(),
			})
			.collect();
		let moment = Moment {
			facts: &facts,
			notices: &self.notices,
			quiet: &Quiet::default(),
			at: TimeOfDay::read(at).unwrap(),
		};
		self.ringer.hear(&moment, |_, _| {
			(Say::Plan { why: None }, SystemTime::UNIX_EPOCH)
		});
	}

	fn told(&self) -> Vec<i64> {
		(self.ringer.inbox().alerts.iter())
			.map(|alert| id(alert.about))
			.collect()
	}

	fn missed(&self) -> Vec<i64> {
		let missed = self.ringer.inbox().missed.iter();
		missed.flat_map(|it| &it.about).map(|&it| id(it)).collect()
	}

	fn serial(&self) -> u64 {
		self.ringer.inbox().alerts[0].serial
	}
}

fn id(about: About) -> i64 {
	match about {
		About::Task(task) => task.0,
		About::Bot(bot) => bot.0,
		About::Account(_) => 0,
	}
}

const QUESTION: Option<Reason> = Some(Reason::Question(QuestionId(1)));
const ANOTHER: Option<Reason> = Some(Reason::Question(QuestionId(2)));
const PLAN: Option<Reason> = Some(Reason::Plan);
const READY: Option<Reason> = Some(Reason::Ready);

#[test]
fn nothing_is_told_for_what_was_already_so() {
	let mut bell = Bell::open(2, &[1]);
	assert!(bell.told().is_empty());
	assert_eq!(bell.ringer.inbox().waiting, 1);
	// Its conversation is read later, and the reason gets a finer name.
	bell.hear(NOON, &[(1, QUESTION), (2, None)]);
	assert!(bell.told().is_empty());
	// Once it has worked again, it is news like any other.
	bell.hear(NOON, &[(1, None), (2, None)]);
	bell.hear(NOON, &[(1, READY), (2, None)]);
	assert_eq!(bell.told(), [1]);
}

#[test]
fn the_same_thing_is_never_told_twice() {
	let mut bell = Bell::open(1, &[]);
	bell.hear(NOON, &[(1, QUESTION)]);
	let first = bell.serial();
	bell.hear(NOON, &[(1, QUESTION)]);
	assert_eq!(bell.serial(), first);
	bell.ringer.dismiss(first);
	bell.hear(NOON, &[(1, QUESTION)]);
	assert!(bell.told().is_empty());
	bell.hear(NOON, &[(1, ANOTHER)]);
	assert_eq!(bell.told(), [1]);
	assert_ne!(bell.serial(), first);
}

#[test]
fn the_window_hears_of_what_it_took_away_itself() {
	let mut bell = Bell::open(1, &[]);
	bell.hear(NOON, &[(1, PLAN)]);
	assert!(bell.ringer.news().is_some());
	assert!(bell.ringer.news().is_none());
	bell.ringer.dismiss(bell.serial());
	assert!(
		bell.ringer
			.news()
			.is_some_and(|inbox| inbox.alerts.is_empty())
	);
}

#[test]
fn what_is_attended_elsewhere_goes_by_itself() {
	let mut bell = Bell::open(3, &[]);
	bell.hear(NOON, &[(1, PLAN), (2, QUESTION), (3, READY)]);
	assert_eq!(bell.told(), [1, 2, 3]);
	// One is approved, and another is closed.
	bell.hear(NOON, &[(1, None), (2, QUESTION)]);
	assert_eq!(bell.told(), [2]);
	assert_eq!(bell.ringer.inbox().waiting, 1);
}

#[test]
fn what_is_in_front_of_the_person_is_not_told() {
	let mut bell = Bell::open(2, &[]);
	bell.ringer
		.look_at(Viewer::HERE, vec![About::Task(TaskId(1))]);
	bell.hear(NOON, &[(1, QUESTION), (2, QUESTION)]);
	assert_eq!(bell.told(), [2]);
	// Looking at it takes its notice away, and leaving does not bring it back.
	bell.ringer
		.look_at(Viewer::HERE, vec![About::Task(TaskId(2))]);
	bell.hear(NOON, &[(1, QUESTION), (2, QUESTION)]);
	bell.ringer.look_at(Viewer::HERE, Vec::new());
	bell.hear(NOON, &[(1, QUESTION), (2, QUESTION)]);
	assert!(bell.told().is_empty());
}

#[test]
fn the_night_is_told_once_and_together() {
	let mut bell = Bell::open(3, &[]);
	bell.hear(NIGHT, &[(1, PLAN), (2, None), (3, None)]);
	bell.hear(NIGHT, &[(1, PLAN), (2, QUESTION), (3, READY)]);
	assert!(bell.told().is_empty() && bell.missed().is_empty());
	assert_eq!(bell.ringer.inbox().waiting, 3);
	// One was attended from the phone before the morning.
	bell.hear("8:00", &[(1, PLAN), (2, QUESTION), (3, None)]);
	assert_eq!((bell.told(), bell.missed()), (vec![], vec![1, 2]));
	let serial = bell.ringer.inbox().missed.as_ref().unwrap().serial;
	bell.hear("8:01", &[(1, PLAN), (2, QUESTION), (3, None)]);
	assert_eq!(bell.ringer.inbox().missed.as_ref().unwrap().serial, serial);
}

#[test]
fn what_the_night_held_back_is_told_when_astreo_was_closed_in_between() {
	let folder = crate::project::testing::Folder::new();
	let path = folder.path().join("astreo.db");
	let about = |id| About::Task(TaskId(id));
	let mut bell = Bell::open(3, &[3]);
	bell.hear(NIGHT, &[(1, QUESTION), (2, READY), (3, PLAN)]);
	{
		let (store, ..) = crate::store::Store::open(&path).unwrap();
		store.keep_held(bell.ringer.to_keep().unwrap()).unwrap();
		assert_eq!(bell.ringer.to_keep(), None);
	}
	let held = crate::store::Store::open(&path).unwrap().0.held().unwrap();
	assert_eq!(held, [about(1), about(2)]);
	bell.ringer = Ringer::holding(held);
	// What it waits for is known only once its conversation has been read.
	bell.hear(NIGHT, &[(1, READY), (2, READY), (3, PLAN)]);
	assert_eq!(bell.ringer.to_keep(), None);
	bell.hear(NIGHT, &[(1, QUESTION), (2, READY), (3, PLAN)]);
	bell.hear("8:00", &[(1, QUESTION), (2, READY), (3, PLAN)]);
	assert_eq!((bell.told(), bell.missed()), (vec![], vec![1, 2]));
	assert_eq!(bell.ringer.to_keep(), Some(&[][..]));
}

#[test]
fn one_thing_of_the_night_is_told_as_itself() {
	let mut bell = Bell::open(1, &[]);
	bell.hear(NIGHT, &[(1, PLAN)]);
	bell.hear("8:00", &[(1, PLAN)]);
	assert_eq!((bell.told(), bell.missed()), (vec![1], vec![]));
}

#[test]
fn only_what_is_wanted_interrupts_and_all_is_counted() {
	let mut bell = Bell::open(2, &[]);
	bell.notices.set(Notice::Plan, Channel::Computer, false);
	bell.hear(NOON, &[(1, PLAN), (2, READY)]);
	assert_eq!(bell.told(), [2]);
	assert_eq!(bell.ringer.inbox().waiting, 2);
	bell.notices.set(Notice::Ready, Channel::Computer, false);
	bell.hear(NOON, &[(1, PLAN), (2, READY)]);
	assert!(bell.told().is_empty());
}

#[test]
fn an_account_that_was_near_its_limit_another_day_tells_when_it_gets_there() {
	let mut bell = Bell::open(0, &[]);
	bell.hear(NOON, &[(1, Some(Reason::Mark(Mark::Warning, None)))]);
	assert!(bell.told().is_empty());
	bell.hear(NOON, &[(1, Some(Reason::Mark(Mark::Stop, None)))]);
	assert_eq!(bell.told(), [1]);
}
