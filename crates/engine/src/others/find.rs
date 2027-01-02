//! Finding a project by what the person says of it, and something to do in it that its people want and
//! nobody is doing.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::{rules::Rules, words};
use crate::forge::{Ended, Error, Event, GitHub, Issue, Listing, Slug};

const DAY: Duration = Duration::from_secs(24 * 3600);
/// A project where nothing moves for this long does not answer.
const QUIET: Duration = Duration::from_secs(365 * 24 * 3600);
/// Who said that they would do something and did not in this long, is not doing it.
const PATIENCE: Duration = Duration::from_secs(60 * 24 * 3600);
/// What is asked of GitHub for each one is a call.
const LOOKED_AT: usize = 8;

/// A project, and maybe something of it, that the person gave with its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
	pub slug: Slug,
	pub issue: Option<u64>,
}

impl Link {
	/// The first address of GitHub in what was said, or all of it when it is only `owner/name`.
	pub fn read(said: &str) -> Option<Self> {
		let hosts = ["https://github.com/", "http://github.com/", "github.com/"];
		let word =
			said.split(|letter: char| letter.is_whitespace() || "<>()[]\"'`".contains(letter));
		let address = word
			.filter_map(|word| hosts.iter().find_map(|host| word.strip_prefix(host)))
			.next();
		let path = match address {
			Some(path) => path,
			None => Some(said.trim()).filter(|said| said.split('/').count() == 2)?,
		};
		let path = path.split(['?', '#']).next().unwrap_or_default();
		let path = path.trim_end_matches(['.', ',', ';', ':', '!']);
		let mut parts = path.split('/');
		let (owner, name) = (parts.next()?, parts.next()?);
		let issue = match (parts.next(), parts.next()) {
			(Some("issues"), Some(number)) => number.parse().ok(),
			_ => None,
		};
		let slug = crate::forge::slug(&format!("{owner}/{name}"))?;
		Some(Self { slug, issue })
	}
}

/// Why a project is not one to send things to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unfit {
	/// Not everybody can see it.
	Private,
	/// Its people left it as it is.
	Archived,
	/// It only takes changes from its own people.
	Closed,
	/// Nothing has moved there for a year.
	Quiet,
	/// The person can write in it: it is not of others.
	Own,
}

impl Unfit {
	/// For a model.
	pub(crate) fn tell(self) -> &'static str {
		match self {
			Self::Private => {
				"It is private: it is not one to send changes to, but `bring_project` can bring it."
			}
			Self::Archived => "Its people archived it: it takes no changes.",
			Self::Closed => "It only takes changes from its own people.",
			Self::Quiet => "Nothing has moved there for a year: nobody may answer.",
			Self::Own => {
				"The person can write in it: it is theirs, and `bring_project` brings it as one more."
			}
		}
	}
}

/// What is known of a project before it is brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Studied {
	pub listing: Listing,
	pub unfit: Option<Unfit>,
	/// How many changes of people from outside it took in the last year, among the last fifty.
	pub taken: usize,
	/// The same of those that it did not.
	pub left: usize,
	pub rules: Rules,
}

/// Why something open is not free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
	Closed,
	Locked,
	/// Its people gave it to someone.
	Assigned,
	/// There is a pull request for it, open or taken.
	HasPull,
	/// Someone said that they would do it.
	Promised,
	/// It is not something to do: a question, something repeated or that they do not want.
	NotWork,
}

/// Something of a project that could be done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
	pub issue: Issue,
	/// Its people say that it is good to start with, or ask for help with it.
	pub wanted: bool,
}

impl GitHub {
	/// The project of an address, or those that go with some words.
	pub fn look_for(&self, said: &str) -> Result<Vec<Listing>, Error> {
		match Link::read(said) {
			Some(link) => Ok(vec![self.listing(&link.slug)?]),
			None => self.search(said),
		}
	}

	/// Whether a project is alive and takes changes, and how it wants them.
	pub fn study(&self, slug: &Slug) -> Result<Studied, Error> {
		let listing = self.listing(slug)?;
		let ended = self.ended(&listing.slug)?;
		let rules = self.rules(&listing.slug)?;
		Ok(study(listing, &ended, rules, SystemTime::now()))
	}

	/// How a project wants its changes, also when what says it is common to all those of its owner.
	pub(crate) fn rules(&self, slug: &Slug) -> Result<Rules, Error> {
		let find = |slug: &Slug| {
			Rules::find(
				|folder| self.files(slug, folder),
				|path| self.file(slug, path),
			)
		};
		let rules = find(slug)?;
		if rules.says_how() {
			return Ok(rules);
		}
		let common = Slug {
			name: ".github".into(),
			..slug.clone()
		};
		Ok(rules.with_common(find(&common)?))
	}

	/// What could be done in a project, first what its people ask for.
	pub fn work(&self, slug: &Slug) -> Result<Vec<Work>, Error> {
		let now = SystemTime::now();
		let mut free: Vec<Issue> = (self.free_issues(slug)?.into_iter())
			.filter(|issue| busy(issue, &[], now).is_none())
			.collect();
		free.sort_by_key(|issue| !is_wanted(issue));
		let mut work = Vec::new();
		for issue in free.into_iter().take(LOOKED_AT) {
			let events = self.events(slug, issue.number)?;
			if busy(&issue, &events, now).is_none() {
				let wanted = is_wanted(&issue);
				work.push(Work { issue, wanted });
			}
		}
		Ok(work)
	}

	/// Something that the person chose, and why not to do it if there is a reason.
	pub fn chosen(&self, slug: &Slug, number: u64) -> Result<(Issue, Option<Busy>), Error> {
		let issue = self.issue(slug, number)?;
		let events = self.events(slug, number)?;
		let busy = busy(&issue, &events, SystemTime::now());
		Ok((issue, busy))
	}
}

fn study(listing: Listing, ended: &[Ended], rules: Rules, now: SystemTime) -> Studied {
	let age = |at: SystemTime| now.duration_since(at).unwrap_or_default();
	let outside = || ended.iter().filter(|pull| pull.from_outside);
	let taken = outside()
		.filter(|pull| pull.merged.is_some_and(|at| age(at) < QUIET))
		.count();
	let left = outside().filter(|pull| pull.merged.is_none()).count();
	Studied {
		unfit: unfit(&listing, now),
		listing,
		taken,
		left,
		rules,
	}
}

pub(super) fn unfit(listing: &Listing, now: SystemTime) -> Option<Unfit> {
	let quiet = listing
		.pushed_at
		.is_none_or(|at| now.duration_since(at).unwrap_or_default() > QUIET);
	match listing {
		it if it.can_push => Some(Unfit::Own),
		it if !it.public => Some(Unfit::Private),
		it if it.archived => Some(Unfit::Archived),
		it if !it.takes_pulls => Some(Unfit::Closed),
		_ if quiet => Some(Unfit::Quiet),
		_ => None,
	}
}

fn has_label(issue: &Issue, words: &[&str]) -> bool {
	issue.labels.iter().any(|label| {
		let label = label.to_lowercase().replace(['-', '_'], " ");
		words.iter().any(|word| label.contains(word))
	})
}

fn is_wanted(issue: &Issue) -> bool {
	has_label(
		issue,
		&[
			"good first",
			"help wanted",
			"easy",
			"beginner",
			"up for grabs",
		],
	)
}

fn busy(issue: &Issue, events: &[Event], now: SystemTime) -> Option<Busy> {
	const NOT_WORK: [&str; 12] = [
		"question",
		"duplicate",
		"invalid",
		"wontfix",
		"won't fix",
		"discussion",
		"blocked",
		"on hold",
		"stale",
		"needs info",
		"upstream",
		"cannot reproduce",
	];
	const PROMISES: [&str; 9] = [
		"i'm working on",
		"i am working on",
		"working on this",
		"working on it",
		"i'll take",
		"i will take",
		"assign me",
		"assign this to me",
		"can i work on",
	];
	let pull = events
		.iter()
		.any(|event| matches!(event, Event::Pull { open, merged } if *open || *merged));
	let promised = || {
		events.iter().any(|event| match event {
			Event::Comment { at, body } => {
				let body = body.to_lowercase().replace('’', "'");
				let is_old =
					at.is_some_and(|at| now.duration_since(at).unwrap_or_default() > PATIENCE);
				!is_old && PROMISES.iter().any(|promise| body.contains(promise))
			}
			Event::Pull { .. } => false,
		})
	};
	match issue {
		it if !it.open || it.is_pull => Some(Busy::Closed),
		it if it.locked => Some(Busy::Locked),
		it if it.assigned => Some(Busy::Assigned),
		_ if pull => Some(Busy::HasPull),
		it if has_label(it, &NOT_WORK) => Some(Busy::NotWork),
		_ if promised() => Some(Busy::Promised),
		_ => None,
	}
}

/// How long ago, for a model.
fn ago(at: Option<SystemTime>) -> String {
	let days = at.map(|at| at.elapsed().unwrap_or_default().as_secs() / DAY.as_secs());
	days.map_or("nobody knows when".into(), |days| {
		format!("{days} days ago")
	})
}

/// What a bot reads of some projects. What was written by others is between marks.
pub fn tell_projects(found: &[Listing]) -> String {
	let line = |it: &Listing| {
		format!(
			"{}: {} ({}, {} stars, last change {}{})",
			it.slug,
			it.about,
			it.language.as_deref().unwrap_or("no language"),
			it.stars,
			ago(it.pushed_at),
			if it.archived { ", archived" } else { "" }
		)
	};
	let lines: Vec<_> = found.iter().map(line).collect();
	words::framed("These are the projects that were found.", &lines.join("\n"))
}

impl Studied {
	/// The same of one project, with what its people say that matters to the person.
	pub fn tell(&self) -> String {
		let it = &self.listing;
		let unfit = (self.unfit).map_or("Changes can be sent to it.", Unfit::tell);
		let mut first = format!(
			"{}. {unfit} Of the last changes that people from outside sent, {} were taken and {} were not.",
			it.slug, self.taken, self.left
		);
		if self.rules.sign_off {
			first.push_str(
				" It wants each commit signed off, which Astreo does in the name of the person.",
			);
		}
		if self.rules.agreement {
			first.push_str(" It asks for an agreement that only the person can sign, on its page.");
		}
		let ai = match &self.rules.ai[..] {
			[] => "It says nothing of what is made with an AI.".into(),
			ai => format!(
				"What it says of what is made with an AI, which the person has to know:\n{}",
				ai.join("\n")
			),
		};
		words::framed(&first, &format!("{}\n\n{ai}", it.about))
	}
}

/// The same of what could be done in one.
pub fn tell_work(work: &[Work]) -> String {
	let line = |it: &Work| {
		format!(
			"#{}{} {} [{}] ({} comments, moved {})",
			it.issue.number,
			if it.wanted { " (help is wanted)" } else { "" },
			it.issue.title,
			it.issue.labels.join(", "),
			it.issue.comments,
			ago(it.issue.updated_at)
		)
	};
	let lines: Vec<_> = work.iter().map(line).collect();
	words::framed(
		"These are open, and nobody seems to be doing them.",
		&lines.join("\n"),
	)
}

/// And of one of them, with all that it says.
pub fn tell_issue(issue: &Issue, busy: Option<Busy>) -> String {
	let busy = match busy {
		None => "It is open and nobody seems to be doing it.",
		Some(Busy::Closed) => "It is closed.",
		Some(Busy::Locked) => "Its people locked it.",
		Some(Busy::Assigned) => "Someone already has it.",
		Some(Busy::HasPull) => "There is a pull request for it.",
		Some(Busy::Promised) => "Someone said lately that they would do it.",
		Some(Busy::NotWork) => "Its people do not take it as something to do.",
	};
	let text = format!("{}\n\n{}", issue.title, issue.body);
	words::framed(&format!("Issue {}. {busy}", issue.number), &text)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_project_is_known_by_its_address_and_only_by_one_of_github() {
		let read = |said: &str| Link::read(said).map(|it| (it.slug.to_string(), it.issue));
		let fd = |issue| Some(("sharkdp/fd".to_owned(), issue));
		assert_eq!(read("https://github.com/sharkdp/fd"), fd(None));
		assert_eq!(read("look at github.com/sharkdp/fd.git, please"), fd(None));
		assert_eq!(
			read("fix <https://github.com/sharkdp/fd/issues/12?x=1#c> now"),
			fd(Some(12))
		);
		assert_eq!(read(" sharkdp/fd "), fd(None));
		assert_eq!(read("the library of drawing, and/or its web"), None);
		assert_eq!(read("https://github.com.evil.test/a/b"), None);
		assert_eq!(read("https://evil.test/github.com/a/b"), None);
		assert_eq!(read("https://github.com/--upload-pack=x/.."), None);
		assert_eq!(read("-u/x"), None);
	}

	fn an_issue() -> Issue {
		Issue {
			number: 7,
			title: "Wrong hour".into(),
			body: String::new(),
			url: "https://github.com/a/b/issues/7".into(),
			labels: vec!["bug".into()],
			comments: 0,
			updated_at: None,
			open: true,
			locked: false,
			assigned: false,
			is_pull: false,
		}
	}

	#[test]
	fn what_somebody_is_doing_is_not_offered() {
		let now = SystemTime::now();
		let said = |days: u32, body: &str| {
			vec![Event::Comment {
				at: Some(now - DAY * days),
				body: body.into(),
			}]
		};
		let free = an_issue();
		assert_eq!(busy(&free, &said(2, "It fails for me too"), now), None);
		assert_eq!(
			busy(&free, &said(2, "I’m working on this!"), now),
			Some(Busy::Promised)
		);
		assert_eq!(busy(&free, &said(200, "I'll take it"), now), None);
		let pull = |open, merged| vec![Event::Pull { open, merged }];
		assert_eq!(busy(&free, &pull(true, false), now), Some(Busy::HasPull));
		assert_eq!(busy(&free, &pull(false, false), now), None);
		let asked = Issue {
			labels: vec!["kind/Question".into()],
			..an_issue()
		};
		assert_eq!(busy(&asked, &[], now), Some(Busy::NotWork));
	}
}
