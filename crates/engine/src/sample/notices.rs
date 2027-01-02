//! The two notices of the drawing.

use std::{
	sync::Arc,
	time::{Duration, SystemTime},
};

use crate::{
	About, Alert, Inbox, Notice, QuestionId, Say, TaskId,
	plan::{Delicate, Reason},
};

pub fn inbox(now: SystemTime) -> Inbox {
	let plan = Alert {
		serial: 1,
		about: About::Task(TaskId(4)),
		notice: Notice::Plan,
		say: Say::Plan {
			why: Some(Reason::Touches(Delicate::Payments)),
		},
		since: now - Duration::from_secs(9 * 60),
	};
	let question = Alert {
		serial: 2,
		about: About::Task(TaskId(6)),
		notice: Notice::Question,
		say: Say::Question {
			question: QuestionId(2),
			text: "¿Una cita repetida se borra entera o solo ese día?".into(),
			options: vec!["Entera".into(), "Solo ese día".into()],
			reaching: None,
			permission: false,
			several: false,
		},
		since: now,
	};
	Inbox {
		alerts: vec![Arc::new(plan), Arc::new(question)],
		missed: None,
		waiting: 2,
	}
}
