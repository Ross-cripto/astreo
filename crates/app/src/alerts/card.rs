//! What each notice says, from what the engine says of it.

use std::{sync::Arc, time::Duration};

use astreo_engine::{About, Alert, Command, Inbox, Mark, Say, Stuck};
use gpui::App;

use super::words::{self, sentence};
use crate::{look, state::AppState, text};

/// The most notices in sight at once.
const SHOWN: usize = 3;
/// The longest option that is a button.
const OPTION: usize = 24;
/// The age from which a wait is said in the colour of what is late.
const LATE: Duration = Duration::from_secs(5 * 60);

/// The notices in sight, the oldest first, and what waits behind them.
pub fn in_sight(inbox: &Inbox) -> (&[Arc<Alert>], Vec<About>) {
	let all = &inbox.alerts;
	let shown = if inbox.missed.is_none() && all.len() <= SHOWN {
		all.len()
	} else {
		all.len().min(SHOWN - 1)
	};
	let (older, shown) = all.split_at(all.len() - shown);
	(shown, older.iter().map(|alert| alert.about).collect())
}

pub enum Button {
	Plan,
	/// With the text of the option.
	Option(String),
	/// Opens the task to answer there.
	Answer,
}

pub struct Card {
	pub title: String,
	pub project: Option<String>,
	pub age: String,
	pub late: bool,
	pub said: String,
	/// Every letter of it has to be in sight, as the person can say yes to it right there.
	pub whole: bool,
	pub buttons: Vec<Button>,
}

/// The answer that the option at that place of a notice gives.
pub fn answer(alert: &Alert, index: usize) -> Option<Command> {
	match (alert.about, &alert.say) {
		(
			About::Task(task),
			Say::Question {
				question, options, ..
			},
		) => Some(Command::Answer {
			task,
			question: *question,
			text: options.get(index)?.clone(),
		}),
		_ => None,
	}
}

impl Card {
	/// All of it in a row, as a screen reader says it.
	pub fn spoken(&self) -> String {
		let project = self.project.as_deref().unwrap_or_default();
		let parts = [self.title.as_str(), project, self.said.as_str()];
		let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
		parts.join(". ")
	}
}

/// The name of a task or of a bot. Empty for what is not there any more.
pub fn name(about: About, state: &AppState) -> String {
	match about {
		About::Task(task) => state.world.task(task).map(|task| task.title.clone()),
		About::Bot(bot) => state.world.bot(bot).map(|bot| bot.name.clone()),
		About::Account(agent) => Some(look::agent_name(agent).to_owned()),
	}
	.unwrap_or_default()
}

pub fn card(alert: &Alert, state: &AppState, cx: &App) -> Card {
	let project = match alert.about {
		About::Task(task) => (state.world.task(task))
			.and_then(|task| state.world.project(task.project))
			.map(|project| project.name.clone()),
		About::Bot(_) | About::Account(_) => None,
	};
	let waited = state.now.duration_since(alert.since).unwrap_or_default();
	let mut buttons = Vec::new();
	let mut whole = false;
	let said = match &alert.say {
		Say::Question {
			text,
			options,
			permission,
			several,
			reaching,
			..
		} => {
			let reaching = reaching.as_ref();
			let text = text::reaching::asks_in_line(text, reaching, cx);
			let said = if *permission {
				words::permission(&text)
			} else {
				sentence(&text)
			};
			// An option is someone else's text too, and has to be read in full to be chosen.
			let options = options.iter();
			let options = options.map(|option| text::reaching::option(option, reaching, cx));
			let options: Vec<String> = options.collect();
			let short = options.iter().all(|option| {
				let clean = sentence(option);
				clean.text == *option && option.chars().count() <= OPTION
			});
			let here = (1..=SHOWN).contains(&options.len())
				&& short
				&& !several
				&& (said.whole || !permission);
			if here {
				buttons.extend(options.into_iter().map(Button::Option));
			} else {
				buttons.push(Button::Answer);
			}
			whole = *permission && said.whole;
			or(said.text, text::alerts::asks(cx))
		}
		Say::Plan { why } => {
			buttons.push(Button::Plan);
			match why {
				Some(why) => text::alerts::plan_for(&text::review::reason(*why, cx), cx),
				None => text::alerts::plan_first(cx).to_owned(),
			}
		}
		Say::Ready { files: 0, said } => or(
			said.as_deref()
				.map_or_else(String::new, |it| sentence(it).text),
			text::alerts::finished(cx),
		),
		Say::Ready { files, .. } => text::alerts::to_review(*files, cx),
		Say::Stuck(stuck) => {
			let agent = match alert.about {
				About::Task(task) => state
					.world
					.task(task)
					.map(|task| look::agent_name(task.agent)),
				About::Bot(_) | About::Account(_) => None,
			}
			.unwrap_or_default();
			let said = match stuck {
				Stuck::Halt(halt) => text::halt::say_halt(halt, agent, state.now, cx),
				Stuck::Trouble(trouble) => text::halt::say_trouble(trouble, agent, state.now, cx),
			};
			match said.detail {
				Some(detail) => sentence(&text::alerts::stuck(&said.what, &detail, cx)).text,
				None => said.what,
			}
		}
		Say::Bot { said } => or(sentence(said).text, text::alerts::bot_spoke(cx)),
		Say::Account {
			mark: Mark::Warning,
			used,
			..
		} => text::usage::spent_this_week(&text::usage::percent(*used, cx), cx),
		Say::Account {
			mark: Mark::Stop,
			renews_at,
			..
		} => {
			let at = renews_at.filter(|at| *at > state.now);
			let stopped = text::alerts::got_to_the_limit(cx);
			at.map_or_else(
				|| stopped.to_owned(),
				|at| {
					let until = text::usage::moment(at, state.now, cx).until;
					text::alerts::stuck(stopped, &text::halt::until(&until, cx), cx)
				},
			)
		}
	};
	Card {
		title: name(alert.about, state),
		project,
		age: text::time::ago(alert.since, state.now, cx),
		late: waited >= LATE,
		said,
		whole,
		buttons,
	}
}

fn or(said: String, otherwise: &str) -> String {
	if said.is_empty() {
		otherwise.to_owned()
	} else {
		said
	}
}
