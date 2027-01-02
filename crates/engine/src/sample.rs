//! The projects, bots and tasks drawn in the design.

pub mod agents;
mod board;
mod bots;
mod browse;
mod harness;
mod home;
mod keys;
mod notices;
mod plan;
mod project_code;
mod project_history;
mod project_summary;
mod project_tasks;
pub mod pulls;
mod reach;
mod review;
mod settings;
#[cfg(test)]
mod tests;
mod usage;
mod web;
mod welcome;

pub use board::empty_board;
pub use bots::{BotScene, bot_scene, lines};
pub use browse::DrawnCode;
pub use harness::{harness, harness_talk_after, harnesses_after};
pub use home::{ADDED, adds_others, adds_own, available, begins, empty_project, makes_agent};
pub use keys::keys;
pub use notices::inbox;
pub use plan::plan;
pub use project_code::{BRANCH, OPEN, bars, blame, code, content, marks, tree};
pub use project_history::history;
pub use project_summary::{new_project, summary, summary_of};
pub use project_tasks::{first_tasks_page, pull_request, tasks_page};
pub use reach::{calling, looking_for};
pub use review::{BIZUM, audit, facts, note, review};
pub use settings::{computer, settings};
use std::{collections::HashMap, sync::Arc, time::SystemTime};

use usage::{accounts, usage};

use crate::{Data, example, project::Period};

pub use crate::example::{
	AYUDANTE, PDF, RECETARIO, VIGIA, harness::harness_talk, harness::harnesses, in_english,
	review_of,
};
pub(crate) use crate::example::{DAY, HOUR, MINUTE, changes, world};
pub use usage::{all_at_work, nothing_spent};
pub use web::{flights, payment, pointed, web, web_at, web_over_another};
pub use welcome::{linking, writers};

pub fn data(now: SystemTime) -> Data {
	let mut data = Data {
		computer: Arc::new(computer(now)),
		summaries: [Period::Week, Period::Month, Period::All]
			.map(|period| ((RECETARIO, period), Arc::new(summary_of(period))))
			.into(),
		tasks_pages: HashMap::from([(RECETARIO, Arc::new(tasks_page(now)))]),
		usage: usage(),
		accounts: accounts(now),
		agents: agents::sample(now),
		available: available(),
		code: browse::code(now),
		files: reach::files(),
		at_hand: HashMap::from([(PDF, Arc::new(reach::at_hand()))]),
		keys: keys(now),
		..example::data(now)
	};
	bots::add(&mut data.bots, now);
	review::add(&mut data.reviews);
	board::add(&mut data, now);
	data
}
