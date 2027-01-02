//! What a bot may do. [`may`] is the only place where it is decided, and its answer is no unless
//! the person said yes.

use std::{path::PathBuf, time::SystemTime};

use serde::{Deserialize, Serialize};

use crate::{ProjectId, forge::Slug, others::Fork};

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
	/// Send a project to the account of the person for the first time, asked and done as that one.
	/// `public` is only what the person chose in the question: a bot never asks for it.
	UploadProject {
		project: ProjectId,
		to: Slug,
		public: bool,
	},
}

impl Power {
	/// Whether a yes to this is also a yes to `other`.
	pub(crate) fn covers(&self, other: &Self) -> bool {
		match (self, other) {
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
			| Self::BringProject { .. } => None,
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

/// Decides whether a bot may do something now.
///
/// `once` is what the person said yes to for one time, and `today` what it has already done since
/// midnight. Of all the abilities that talk about it, the most careful one wins.
pub fn may(abilities: &[Ability], once: &[Power], today: &[Power], power: &Power) -> Verdict {
	let mut verdict = Verdict::No;
	for ability in abilities {
		let Some(given) = ability.power.as_ref().filter(|given| given.covers(power)) else {
			continue;
		};
		match ability.leave {
			Leave::Never => return Verdict::No,
			Leave::Ask => verdict = Verdict::Ask,
			Leave::Given { per_day, .. } => {
				let done = today.iter().filter(|done| given.covers(done)).count();
				if per_day.is_some_and(|most| done >= most as usize) {
					verdict = Verdict::Ask;
				} else if verdict == Verdict::No {
					verdict = Verdict::Yes;
				}
			}
		}
	}
	if verdict == Verdict::Ask && once.contains(power) {
		verdict = Verdict::YesOnce;
	}
	verdict
}

/// Whether the person said that it is not its thing, which no other yes changes.
pub(crate) fn is_never(abilities: &[Ability], power: &Power) -> bool {
	abilities.iter().any(|ability| {
		let covers = (ability.power.as_ref()).is_some_and(|given| given.covers(power));
		ability.leave == Leave::Never && covers
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	const TASKS: Power = Power::OpenTasks {
		project: ProjectId(2),
	};

	fn ability(power: &Power, leave: Leave) -> Ability {
		Ability {
			text: String::new(),
			power: Some(power.clone()),
			leave,
		}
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
		let only_said = Ability {
			text: "Everything".into(),
			power: None,
			leave: given(None),
		};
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
}
