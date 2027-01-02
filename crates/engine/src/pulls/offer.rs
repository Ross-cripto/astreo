//! Sending to a project of others. What would leave is told whole first, and the yes of the person is
//! for that and nothing else: if anything is not as it was told, they are asked again.

use std::{
	fs,
	sync::Arc,
	thread,
	time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use super::{
	PullStep, Record, Trouble,
	send::{Job, stay_secret, takes_more},
	words,
};
use crate::{
	Changes, GitError, TaskId,
	engine::State,
	forge::{self, NewPullRequest, Repository as Place, Slug},
	git::{self, Leaving, Unsaid},
	others::{self, OfferId, Rules, Theirs},
};

/// GitHub goes on making a copy of a project after it says that it did.
const COPIED: Duration = Duration::from_secs(60);
/// How many branches of the person can have the name of one of ours.
const NAMES: usize = 20;
/// More than this nobody reads, and GitHub does not take it.
const LONGEST: usize = 30_000;

/// All that leaves this computer if the person says yes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
	pub id: OfferId,
	/// The project that gets it.
	pub to: Slug,
	/// The branch of it where the changes would go.
	pub base: String,
	/// The copy of the project in the account of the person, which is the one that sends it.
	pub from: Slug,
	/// That copy is not there yet, so it is made first.
	pub makes_copy: bool,
	pub branch: String,
	/// Who the commit says that made it.
	pub name: String,
	pub email: String,
	/// The commit and the pull request are called this.
	pub title: String,
	/// The text of the pull request. When there is one open, a comment in it, if it is not empty.
	pub body: String,
	/// The pull request that gets it, when there is one open.
	pub adds_to: Option<u64>,
	/// How the project asks for its changes.
	pub rules: Rules,
	pub(super) leaving: Leaving,
	/// Of when is the last comment that the person had in front.
	seen: Option<SystemTime>,
}

impl Offer {
	/// One that leads nowhere, to be drawn.
	#[cfg(feature = "sample")]
	pub(crate) fn drawn(changes: Arc<Changes>, title: &str, body: &str) -> Self {
		let slug = |owner: &str| Slug {
			owner: owner.into(),
			name: "fechas-js".into(),
		};
		Self {
			id: OfferId(1),
			to: slug("fechas"),
			base: "main".into(),
			from: slug("ana"),
			makes_copy: true,
			branch: "cambio-de-hora".into(),
			name: "Ana".into(),
			email: "7+ana@users.noreply.github.com".into(),
			title: title.into(),
			body: body.into(),
			adds_to: None,
			rules: Rules {
				sign_off: true,
				ai: vec![
					"If you used an AI tool, say which one and check every line yourself.".into(),
				],
				..Rules::default()
			},
			leaving: Leaving::drawn(changes, vec![("hora.sh".into(), Unsaid::Program)]),
			seen: None,
		}
	}

	pub fn changes(&self) -> &Arc<Changes> {
		&self.leaving.changes
	}

	/// What is in the changes and is not seen by reading them, by file.
	pub fn unsaid(&self) -> &[(String, Unsaid)] {
		&self.leaving.unsaid
	}

	/// What the commit says.
	pub fn message(&self) -> String {
		let Self {
			title, name, email, ..
		} = self;
		if self.rules.sign_off {
			format!("{title}\n\nSigned-off-by: {name} <{email}>\n")
		} else {
			format!("{title}\n")
		}
	}

	/// Whether the yes to `told` is a yes to this one. The words are the ones that the person has in
	/// front, so they come with their yes.
	fn is_as(&self, told: &Self) -> bool {
		// They can have said yes to the copy before, when something else failed after.
		let makes_no_more = told.makes_copy || !self.makes_copy;
		let same = Self {
			id: told.id,
			title: told.title.clone(),
			body: told.body.clone(),
			makes_copy: told.makes_copy,
			seen: told.seen,
			..self.clone()
		};
		makes_no_more && same == *told
	}
}

enum Said {
	Sent(Record, Theirs),
	/// It is not what they saw.
	Changed(Offer, Theirs),
}

impl State {
	/// Finds out what would leave, and tells it. Nothing does.
	pub(super) fn offer_pull(&mut self, job: Job, theirs: Theirs) {
		let task = job.task;
		let id = self.others.next_offer();
		self.change_pull(task, |pull| {
			pull.step = Some(PullStep::Preparing);
			pull.trouble = None;
			pull.offer = None;
		});
		self.work_or(
			"offer",
			move || {
				let mut offer = look(&job, &theirs, id)?;
				(offer.title, offer.body) = write(&job, &offer);
				if offer.changes().files.is_empty()
					&& (offer.adds_to.is_none() || offer.body.is_empty())
				{
					return Err(Trouble::Forge(forge::Error::NothingToOpen));
				}
				Ok(offer)
			},
			move |state, offer| {
				state.change_pull(task, |pull| {
					pull.step = None;
					match offer {
						Ok(offer) => pull.offer = Some(Arc::new(offer)),
						Err(trouble) => pull.trouble = Some(trouble),
					}
				});
			},
			move |state| state.change_pull(task, |pull| pull.step = None),
		);
	}

	/// The person said yes to what they have in front, with these words.
	pub(super) fn send_offer(&mut self, task: TaskId, id: OfferId, title: &str, body: &str) {
		let held = self.pulls.of.get(&task);
		let Some(offer) = held
			.filter(|held| held.view.step.is_none())
			.and_then(|held| held.view.offer.clone())
			.filter(|offer| offer.id == id)
		else {
			return;
		};
		let (Some(theirs), Some(job)) = (self.theirs_of(task).cloned(), self.pull_job(task)) else {
			return;
		};
		let offer = Offer {
			title: others::words::line(title, LONGEST),
			body: others::words::clean(body).trim().to_owned(),
			..Offer::clone(&offer)
		};
		let next = self.others.next_offer();
		self.change_pull(task, |pull| {
			pull.step = Some(PullStep::Committing);
			pull.trouble = None;
		});
		self.work_or(
			"send to others",
			move || send(&job, theirs, offer, next),
			move |state, said| {
				let project = state.data.world.task(task).map(|task| task.project);
				match said {
					Ok(Said::Sent(record, theirs)) => {
						if let Some(project) = project {
							state.keep_theirs(project, theirs);
						}
						state.change_pull(task, |pull| pull.offer = None);
						state.sent(task, Ok(record));
					}
					Ok(Said::Changed(offer, theirs)) => {
						if let Some(project) = project {
							state.keep_theirs(project, theirs);
						}
						state.change_pull(task, |pull| {
							pull.step = None;
							pull.trouble = Some(Trouble::Changed);
							pull.offer = Some(Arc::new(offer));
						});
					}
					Err(trouble) => state.sent(task, Err(trouble)),
				}
			},
			move |state| state.change_pull(task, |pull| pull.step = None),
		);
	}

	/// The person said no, or has seen what is in the way.
	pub(super) fn leave_offer(&mut self, task: TaskId) {
		if self.pulls.of.contains_key(&task) {
			self.change_pull(task, |pull| {
				if pull.step.is_none() {
					pull.offer = None;
					pull.trouble = None;
				}
			});
		}
	}
}

fn at_git<T>(done: Result<T, GitError>) -> Result<T, Trouble> {
	done.map_err(Trouble::Git)
}

fn at_forge<T>(done: Result<T, forge::Error>) -> Result<T, Trouble> {
	done.map_err(Trouble::Forge)
}

/// What there is to send, without its words.
fn look(job: &Job, theirs: &Theirs, id: OfferId) -> Result<Offer, Trouble> {
	let github = &job.github;
	let listing = at_forge(github.listing(&theirs.project))?;
	// A copy of a private one would take it out of where its people have it.
	if !listing.takes_pulls || listing.archived || !listing.public {
		return Err(Trouble::Closed);
	}
	let person = at_forge(github.person())?;
	// GitHub gives it another name when there was something else with that one.
	let is_theirs = |copy: &&Slug| copy.owner.eq_ignore_ascii_case(&person.login);
	let fork = match theirs.copy.as_ref().filter(is_theirs) {
		Some(copy) => at_forge(github.as_copy_of(&listing.slug, copy))?,
		None => None,
	};
	let fork = match fork {
		None => at_forge(github.fork_of(&listing.slug, &person.login))?,
		fork => fork,
	};
	let makes_copy = fork.is_none();
	let from = fork.unwrap_or_else(|| Slug {
		owner: person.login.clone(),
		name: listing.slug.name.clone(),
	});

	let repository = at_git(job.repository())?;
	let (copy, base) = (&job.copy, &listing.default_branch);
	let known = (job.record.as_ref()).filter(|record| record.slug().is(&listing.slug));
	let adds_to = match known {
		Some(record) if takes_more(github, record)? => Some(record.number),
		_ => None,
	};
	let sent = at_git(repository.last_sent(copy))?;
	let branch = match known {
		Some(record) => record.branch.clone(),
		None if makes_copy => copy.branch.clone(),
		None => branch_in(github, &from, &copy.branch, sent.as_deref())?,
	};
	// Others can have added something to what was sent, and so can the person from the page of GitHub.
	if !makes_copy
		&& let Some(sent) = sent
		&& let Some(there) = at_forge(github.head_of(&from, &branch))?
		&& there != sent
	{
		at_git(others::take(&job.project, &from, &branch, &there))?;
		if !at_git(repository.take_back(copy, base, &there))? {
			return Err(Trouble::Git(GitError::Unresolved));
		}
	}
	let leaving = at_git(repository.what_leaves(copy, base, adds_to.is_some()))?;
	stay_secret(job, &leaving.adds)?;
	stay_private(&leaving.adds)?;

	let (name, email) = git::identity(&copy.folder).unzip();
	let old = format!("{}@users.noreply.github.com", person.login);
	let is_shown = |email: &String| {
		let known = [Some(&person.noreply), Some(&old), person.email.as_ref()];
		(known.into_iter().flatten()).any(|known| known.eq_ignore_ascii_case(email))
	};
	Ok(Offer {
		id,
		to: listing.slug,
		base: listing.default_branch,
		from,
		makes_copy,
		branch,
		// An address that they do not show there is not told by us.
		email: email.filter(is_shown).unwrap_or(person.noreply),
		name: [name, person.name]
			.into_iter()
			.flatten()
			.map(|name| as_git_says(&name))
			.find(|name| !name.is_empty())
			.unwrap_or(person.login),
		title: String::new(),
		body: String::new(),
		adds_to,
		rules: theirs.rules.clone(),
		leaving,
		seen: job.seen,
	})
}

/// The name that the branch of a copy has in the copy of the person, which can have one of something else with
/// it. It is the first that is free, or the one that has what was `sent`.
fn branch_in(
	github: &forge::GitHub,
	from: &Slug,
	wanted: &str,
	sent: Option<&str>,
) -> Result<String, Trouble> {
	let more = (2..NAMES).map(|number| format!("{wanted}-{number}"));
	for name in [wanted.to_owned()].into_iter().chain(more) {
		if at_forge(github.head_of(from, &name))?.as_deref() == sent {
			return Ok(name);
		}
	}
	Ok(wanted.to_owned())
}

/// Git takes this away from a name, and a signature that is not as the author's is not taken by many.
fn as_git_says(name: &str) -> String {
	let name = name.replace(['<', '>', '\n'], "");
	let odd = |letter: char| letter <= ' ' || ".,:;\"\\'".contains(letter);
	name.trim_matches(odd).to_owned()
}

/// Many projects ask for it, and the person can say it in another way.
const BY_AGENT: &str = "An AI agent wrote this change.";

fn write(job: &Job, offer: &Offer) -> (String, String) {
	let (private, folder) = (job.private(), &job.copy.folder);
	let written = words::write(&job.title, &job.conversation, &private, folder);
	let told = words::for_others(&private, folder);
	let (title, told) = match told {
		Some(told) => (told.title, Some(told.body)),
		None => (String::new(), None),
	};
	let title = if title.is_empty() {
		written.title
	} else {
		title
	};
	let body = match offer.adds_to {
		Some(_) => told.unwrap_or_default(),
		None => format!("{}\n\n{BY_AGENT}", told.unwrap_or(written.body)),
	};
	let body = others::words::clean(&body).trim().to_owned();
	(others::words::line(&title, LONGEST), body)
}

/// The code of others runs where the paths say who the person is in their computer.
fn stay_private(files: &[(String, String)]) -> Result<(), Trouble> {
	let home = std::env::var("HOME").unwrap_or_default();
	if home.len() < 2 {
		return Ok(());
	}
	let has = |text: &str| {
		text.match_indices(&home).any(|(at, _)| {
			let next = text[at + home.len()..].chars().next();
			next.is_none_or(|letter| !letter.is_alphanumeric())
		})
	};
	match files.iter().find(|(_, text)| has(text)) {
		Some((file, _)) => Err(Trouble::Private { file: file.clone() }),
		None => Ok(()),
	}
}

fn send(job: &Job, mut theirs: Theirs, offer: Offer, next: OfferId) -> Result<Said, Trouble> {
	let now = look(job, &theirs, next)?;
	let again = |now: Offer, theirs| {
		let now = Offer {
			title: offer.title.clone(),
			body: offer.body.clone(),
			..now
		};
		Ok(Said::Changed(now, theirs))
	};
	if !now.is_as(&offer) || offer.title.is_empty() {
		return again(now, theirs);
	}
	stay_secret(
		job,
		&[&offer.title, &offer.body].map(|text| (String::new(), text.clone())),
	)?;

	let github = &job.github;
	let mut made = None;
	if now.makes_copy {
		job.step(PullStep::Copying);
		let copy = at_forge(github.fork(&offer.to))?;
		made = Some(Instant::now());
		if !copy.is(&offer.from) {
			// There was something else with that name, so it is not where they were told.
			theirs.copy = Some(copy.clone());
			let now = Offer {
				from: copy,
				makes_copy: false,
				..now
			};
			return again(now, theirs);
		}
	}
	at_git(others::add_fork(&job.project, &offer.from))?;
	theirs.copy = Some(offer.from.clone());

	let repository = at_git(job.repository())?;
	let place = Place {
		remote: "fork".into(),
		head: offer.from.clone(),
		base: offer.to.clone(),
		default_branch: offer.base.clone(),
		head_default_branch: offer.base.clone(),
		can_push: true,
	};
	let sent = if offer.changes().files.is_empty() {
		at_git(repository.last_sent(&job.copy))?.unwrap_or_default()
	} else {
		let who = (&*offer.name, &*offer.email);
		let commit = repository.make_commit(&job.copy, &offer.leaving, who, &offer.message());
		let commit = at_git(commit)?;
		job.step(PullStep::Pushing);
		let waits = || made.is_some_and(|made| made.elapsed() < COPIED);
		loop {
			match github.push_commit(&job.project, &place, &commit, &offer.branch) {
				Ok(()) => break,
				Err(forge::Error::NoPermission) if waits() => thread::sleep(Duration::from_secs(2)),
				// It can have arrived without its answer.
				Err(_)
					if github.head_of(&offer.from, &offer.branch) == Ok(Some(commit.clone())) =>
				{
					break;
				}
				// Somebody added something right now, so it goes in the copy and they see it.
				Err(forge::Error::RemoteAhead) => {
					let now = look(job, &theirs, next)?;
					return again(now, theirs);
				}
				Err(error) => return Err(Trouble::Forge(error)),
			}
		}
		at_git(repository.note_sent(&job.copy, &commit))?;
		commit
	};

	job.step(PullStep::Opening);
	let record = match (&job.record, offer.adds_to) {
		(Some(known), Some(number)) => {
			if !offer.body.is_empty() {
				at_forge(github.comment(&offer.to, number, &offer.body))?;
			}
			let seen = offer
				.seen
				.and_then(|seen| seen.duration_since(UNIX_EPOCH).ok());
			Record {
				sent,
				answered: seen.map(|seen| seen.as_secs()).or(known.answered),
				..known.clone()
			}
		}
		_ => {
			let new = NewPullRequest {
				branch: offer.branch.clone(),
				title: offer.title.clone(),
				body: offer.body.clone(),
				draft: false,
				base: Some(offer.base.clone()),
			};
			let opened = match at_forge(github.find(&place, &offer.branch))? {
				Some(opened) if opened.open => opened,
				_ => at_forge(github.open(&place, &new))?,
			};
			Record::new(&offer.to, opened, &offer.branch, sent)
		}
	};
	// The next time it would be said again.
	_ = fs::remove_file(job.private().join(words::FOR_OTHERS));
	Ok(Said::Sent(record, theirs))
}
