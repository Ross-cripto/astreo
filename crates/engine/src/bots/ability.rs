//! What a bot may do. [`may`] is the only place where it is decided, and its answer is no unless
//! the person said yes.

use std::{path::PathBuf, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{ProjectId, QuestionId, forge::Slug, others::Fork};

/// Something a bot can be let to do. What is not here, such as paying or pushing code, no bot can.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
	/// Read the files of a project.
	Read { project: ProjectId },
	/// Run commands in a project, always inside its box.
	Run { project: ProjectId },
	/// Open tasks in a project, for an agent to do.
	OpenTasks { project: ProjectId },
	/// Look at the pages of a host and of the ones under it.
	Browse { host: String },
	/// Use a tool of a server the person connected, by its name.
	Tool { name: String },
	/// Make a folder a project. Only the bot that comes with Astreo does it, and it always asks.
	AddProject { path: PathBuf },
	/// Bring a project of others, and make a copy of it in the account of the person if `fork` says so.
	/// Only the bot that comes with Astreo asks for it, and not even that one does it: the engine does,
	/// when what the person answers is a plain yes.
	BringProject { project: Slug, fork: Fork },
	/// The same in all the projects or all the web, also in what is still to come.
	Everywhere { deed: Deed },
	/// Send a project to the account of the person for the first time, asked and done as that one.
	/// `public` is only what the person chose in the question: a bot never asks for it.
	UploadProject {
		project: ProjectId,
		to: Slug,
		public: bool,
	},
}

/// What a bot does, wherever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deed {
	Read,
	Run,
	OpenTasks,
	Browse,
}

impl Power {
	/// Whether a yes to this is also a yes to `other`.
	pub(crate) fn covers(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Everywhere { deed }, other) => other.deed() == Some(*deed),
			(Self::Browse { host: given }, Self::Browse { host: wanted }) => {
				let (given, wanted) = (plain_host(given), plain_host(wanted));
				// A name without a dot, such as `com`, would let it go almost anywhere.
				given.contains('.')
					&& !given.starts_with('.')
					&& wanted
						.strip_suffix(given.as_str())
						.is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
			}
			_ => self == other,
		}
	}

	pub fn deed(&self) -> Option<Deed> {
		match self {
			Self::Read { .. } => Some(Deed::Read),
			Self::Run { .. } => Some(Deed::Run),
			Self::OpenTasks { .. } => Some(Deed::OpenTasks),
			Self::Browse { .. } => Some(Deed::Browse),
			Self::Everywhere { deed } => Some(*deed),
			Self::Tool { .. }
			| Self::AddProject { .. }
			| Self::BringProject { .. }
			| Self::UploadProject { .. } => None,
		}
	}

	fn is_everywhere(&self) -> bool {
		matches!(self, Self::Everywhere { .. })
	}

	/// Whether a bot can ask for it. What nothing in Astreo does yet is never offered, and neither is
	/// what has no end or always waits for a yes of its own.
	pub(super) fn can_be_wanted(&self) -> bool {
		self.deed().is_some() && !self.is_everywhere()
	}

	/// The project it is about.
	pub fn project(&self) -> Option<ProjectId> {
		match self {
			Self::Read { project }
			| Self::Run { project }
			| Self::OpenTasks { project }
			| Self::UploadProject { project, .. } => Some(*project),
			Self::Browse { .. }
			| Self::Tool { .. }
			| Self::AddProject { .. }
			| Self::BringProject { .. }
			| Self::Everywhere { .. } => None,
		}
	}
}

fn plain_host(host: &str) -> String {
	host.trim_end_matches('.').to_ascii_lowercase()
}

/// A line of what a bot can and can't do, in the person's words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ability {
	pub text: String,
	/// What it is for Astreo. Without one it is only said to the bot: there is nothing to let it do.
	pub power: Option<Power>,
	pub leave: Leave,
	/// What the person said yes to it for, in the words of the bot. No rule can tell whether something
	/// is for that, so the bot says why each time, for the person to see it.
	#[serde(default)]
	pub only: String,
	/// The request it was given in. What was asked for together is counted together.
	#[serde(default)]
	pub request: Option<QuestionId>,
}

impl Ability {
	pub fn new(text: impl Into<String>, power: Option<Power>, leave: Leave) -> Self {
		Self {
			text: text.into(),
			power,
			leave,
			only: String::new(),
			request: None,
		}
	}

	pub(crate) fn covers(&self, power: &Power) -> bool {
		(self.power.as_ref()).is_some_and(|given| given.covers(power))
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leave {
	/// The person said yes. Over `per_day` it asks again.
	Given {
		since: SystemTime,
		per_day: Option<u32>,
	},
	/// It asks each time.
	Ask,
	/// It is not its thing, whatever else says.
	Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
	Yes,
	/// Yes, with the leave the person gave for this time alone, which is spent.
	YesOnce,
	/// The person has to say.
	Ask,
	No,
}

impl Verdict {
	pub(super) fn most_careful(self, other: Self) -> Self {
		let careful = |verdict: &Self| match verdict {
			Self::Yes => 0,
			Self::YesOnce => 1,
			Self::Ask => 2,
			Self::No => 3,
		};
		std::cmp::max_by_key(self, other, careful)
	}
}

/// Decides whether a bot may do something now.
///
/// `once` is what the person said yes to for one time, and `today` what it has already done since
/// midnight. What is not its thing is no, whatever else says. Then what was said of one project or
/// site goes before what was said of all of them, and the most careful one wins.
pub fn may(abilities: &[Ability], once: &[Power], today: &[Power], power: &Power) -> Verdict {
	if is_never(abilities, power) {
		return Verdict::No;
	}
	let about = |everywhere: bool| {
		abilities.iter().filter(move |ability| {
			let given = ability.power.as_ref().filter(|given| given.covers(power));
			given.is_some_and(|given| given.is_everywhere() == everywhere)
		})
	};
	let most_careful = |everywhere: bool| {
		let verdicts = about(everywhere).map(|ability| match ability.leave {
			Leave::Never => Verdict::No,
			Leave::Ask => Verdict::Ask,
			Leave::Given { per_day, .. } => {
				match per_day.is_some_and(|most| done(abilities, ability, today) >= most as usize) {
					true => Verdict::Ask,
					false => Verdict::Yes,
				}
			}
		});
		verdicts.reduce(Verdict::most_careful)
	};
	let verdict = most_careful(false).or_else(|| most_careful(true));
	match verdict.unwrap_or(Verdict::No) {
		Verdict::Ask if once.contains(power) => Verdict::YesOnce,
		verdict => verdict,
	}
}

/// How many times it has done today what was given in the same request.
fn done(abilities: &[Ability], ability: &Ability, today: &[Power]) -> usize {
	let deed = |ability: &Ability| ability.power.as_ref().and_then(Power::deed);
	let together: Vec<_> = (abilities.iter())
		.filter(|other| {
			let same = ability.request.is_some() && other.request == ability.request;
			*other == ability || same && deed(other) == deed(ability)
		})
		.collect();
	let counts = |done: &&Power| together.iter().any(|ability| ability.covers(done));
	today.iter().filter(counts).count()
}

/// Whether the person said that it is not its thing, which no other yes changes.
pub(crate) fn is_never(abilities: &[Ability], power: &Power) -> bool {
	(abilities.iter()).any(|ability| ability.leave == Leave::Never && ability.covers(power))
}

#[cfg(test)]
mod tests {
	use super::*;

	const TASKS: Power = Power::OpenTasks {
		project: ProjectId(2),
	};

	fn ability(power: &Power, leave: Leave) -> Ability {
		Ability::new("", Some(power.clone()), leave)
	}

	fn given(per_day: Option<u32>) -> Leave {
		Leave::Given {
			since: SystemTime::UNIX_EPOCH,
			per_day,
		}
	}

	fn browse(host: &str) -> Power {
		Power::Browse { host: host.into() }
	}

	#[test]
	fn what_nobody_gave_is_no() {
		assert_eq!(may(&[], &[], &[], &TASKS), Verdict::No);
		let only_said = Ability::new("Everything", None, given(None));
		let elsewhere = ability(
			&Power::OpenTasks {
				project: ProjectId(1),
			},
			given(None),
		);
		let other = ability(
			&Power::Read {
				project: ProjectId(2),
			},
			given(None),
		);
		assert_eq!(
			may(&[only_said, elsewhere, other], &[], &[], &TASKS),
			Verdict::No
		);
		// A yes for one time is the answer to a question, and here nothing could be asked.
		assert_eq!(may(&[], &[TASKS], &[], &TASKS), Verdict::No);
	}

	#[test]
	fn the_most_careful_ability_wins_in_any_order() {
		let yes = ability(&TASKS, given(None));
		let ask = ability(&TASKS, Leave::Ask);
		let never = ability(&TASKS, Leave::Never);
		for [a, b] in [[&yes, &ask], [&ask, &yes]] {
			assert_eq!(may(&[a.clone(), b.clone()], &[], &[], &TASKS), Verdict::Ask);
		}
		for [a, b] in [[&yes, &never], [&never, &yes]] {
			let both = [a.clone(), b.clone()];
			assert_eq!(may(&both, &[TASKS], &[], &TASKS), Verdict::No);
		}
	}

	#[test]
	fn over_its_limit_it_asks_and_a_yes_is_for_one_time() {
		let three = [ability(&TASKS, given(Some(3)))];
		let done = [TASKS, TASKS, browse("shop.example"), TASKS];
		assert_eq!(may(&three, &[], &done[..3], &TASKS), Verdict::Yes);
		assert_eq!(may(&three, &[], &done, &TASKS), Verdict::Ask);
		assert_eq!(may(&three, &[TASKS], &done, &TASKS), Verdict::YesOnce);
	}

	#[test]
	fn a_host_covers_the_ones_under_it_and_no_other() {
		let may = |given_host: &str, host: &str| {
			may(
				&[ability(&browse(given_host), given(None))],
				&[],
				&[],
				&browse(host),
			)
		};
		for host in ["shop.example", "www.shop.example", "WWW.Shop.Example."] {
			assert_eq!(may("shop.example", host), Verdict::Yes, "{host}");
		}
		for host in ["badshop.example", "shop.example.evil.test", "example", ""] {
			assert_eq!(may("shop.example", host), Verdict::No, "{host}");
		}
		for too_wide in ["example", "", ".", ".example"] {
			assert_eq!(may(too_wide, "shop.example"), Verdict::No, "{too_wide}");
		}
	}

	#[test]
	fn what_was_said_of_one_project_goes_before_what_was_said_of_all() {
		let all = Power::Everywhere {
			deed: Deed::OpenTasks,
		};
		let (ask, yes) = (Leave::Ask, given(None));
		for (everywhere, here, wanted) in [
			(ask, yes, Verdict::Yes),
			(yes, ask, Verdict::Ask),
			(Leave::Never, yes, Verdict::No),
			(yes, Leave::Never, Verdict::No),
		] {
			let both = [ability(&all, everywhere), ability(&TASKS, here)];
			assert_eq!(may(&both, &[], &[], &TASKS), wanted, "{both:?}");
		}
		let all = [ability(&all, yes)];
		assert_eq!(may(&all, &[], &[], &TASKS), Verdict::Yes);
		let read = Power::Read {
			project: ProjectId(2),
		};
		assert_eq!(may(&all, &[], &[], &read), Verdict::No);
	}

	#[test]
	fn what_was_asked_for_together_is_counted_together() {
		let other = Power::OpenTasks {
			project: ProjectId(3),
		};
		let of = |power: &Power, request: i64| Ability {
			request: Some(QuestionId(request)),
			..ability(power, given(Some(2)))
		};
		let done = [TASKS, other.clone()];
		let together = [of(&TASKS, 1), of(&other, 1)];
		assert_eq!(may(&together, &[], &done[..1], &TASKS), Verdict::Yes);
		assert_eq!(may(&together, &[], &done, &TASKS), Verdict::Ask);
		let apart = [of(&TASKS, 1), of(&other, 2)];
		assert_eq!(may(&apart, &[], &done, &TASKS), Verdict::Yes);
	}
}
