//! From a task's branch to its pull request, and how it is doing.
//!
//! It goes through the person's own `gh`, whose token is never read. Everything here waits for a
//! process or the network: call it through `State::work`, and [`follow`] from a thread of its own
//! that tells the engine with `State::back`.
//!
//! The types say nothing of GitHub, so another forge can give the same ones.

mod create;
mod explore;
mod follow;
mod github;
mod push;
mod remote;

#[cfg(test)]
mod tests;

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

pub use explore::{Ended, Event, Issue, Listing, Person};
pub use follow::{follow, next_wait};
pub use github::GitHub;
pub(crate) use push::is_at;
pub(crate) use remote::slug;

/// Why something could not be done with the forge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
	/// There is no `gh` program.
	NotInstalled,
	SignedOut,
	NoGit,
	/// The project is not in a repository with somewhere to push to.
	NoRemote,
	/// The remote is somewhere else; `host` is empty for a folder of this computer.
	NotGitHub {
		host: String,
	},
	/// Also a repository that does not exist: GitHub does not tell them apart.
	NoPermission,
	Offline,
	RateLimited,
	/// The default branch and the protected ones are never pushed to.
	Protected {
		branch: String,
	},
	/// There is no branch of that name to push.
	NotABranch,
	/// The branch has commits there that are not here, and nothing is ever forced.
	RemoteAhead,
	/// The branch has nothing its base does not have.
	NothingToOpen,
	/// The branch is not there to open a pull request from.
	NotPushed,
	TimedOut,
	/// `detail` is what the program said, for a log.
	Failed(String),
}

/// A repository of the forge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Slug {
	pub owner: String,
	pub name: String,
}

impl std::fmt::Display for Slug {
	fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
		write!(f, "{}/{}", self.owner, self.name)
	}
}

/// Where a project's branches go and where its pull requests are opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
	/// The name git has for the remote, such as `origin`.
	pub remote: String,
	/// Where branches are pushed.
	pub head: Slug,
	/// Where pull requests are opened: `head`, or what it is a fork of.
	pub base: Slug,
	/// The default branch of `base`.
	pub default_branch: String,
	/// The default branch of `head`, which differs only in a fork.
	pub head_default_branch: String,
	pub can_push: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPullRequest {
	pub branch: String,
	pub title: String,
	pub body: String,
	pub draft: bool,
	/// The default branch, if not said.
	pub base: Option<String>,
}

/// A pull request that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
	pub number: u64,
	pub url: String,
	pub open: bool,
}

/// All there is to know of a pull request at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
	pub number: u64,
	pub url: String,
	pub title: String,
	pub state: State,
	pub base: String,
	/// The commit it is at.
	pub head: String,
	/// The one it was merged into, once it was.
	#[serde(default)]
	pub merge_commit: Option<String>,
	pub merging: Merging,
	pub checks: Vec<Check>,
	/// There are more checks than were read.
	pub more_checks: bool,
	/// The last one of each who reviewed it.
	pub reviews: Vec<Review>,
	pub decision: Option<Decision>,
	/// What others wrote and waits for an answer, the oldest first.
	pub to_answer: Vec<Comment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
	Open,
	Draft,
	Merged {
		at: SystemTime,
	},
	/// Closed without merging.
	Closed,
}

/// Whether it could be merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Merging {
	Clean,
	/// A rule asks for something first: a review, a check.
	Blocked,
	/// Its base moved and it must be brought up to date.
	Behind,
	Conflicts,
	/// The forge has not worked it out yet.
	Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
	pub name: String,
	/// What it is part of, such as a workflow.
	pub group: Option<String>,
	pub state: CheckState,
	pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckState {
	/// Not started.
	Pending,
	Running,
	Passed,
	Failed,
	/// It had nothing to do.
	Skipped,
	Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
	pub author: String,
	pub bot: bool,
	pub verdict: Verdict,
	pub body: String,
	pub at: Option<SystemTime>,
	pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
	Approved,
	ChangesRequested,
	Commented,
	Dismissed,
}

/// What the reviews add up to, by the rules of the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
	Approved,
	ChangesRequested,
	ReviewRequired,
}

/// A comment of someone else. Its words are data of others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
	pub author: String,
	pub bot: bool,
	pub body: String,
	/// The file it is about, if it is about one.
	pub path: Option<String>,
	/// None when that line has since changed.
	pub line: Option<u32>,
	pub at: Option<SystemTime>,
	pub url: String,
}

/// When a task closes by itself: this many `days` after its pull request is merged.
pub fn closes_at(merged_at: SystemTime, days: u32) -> SystemTime {
	merged_at + Duration::from_secs(24 * 60 * 60) * days
}

/// Whether the task of a pull request merged at `merged_at` is to be closed `now`.
pub fn is_due(merged_at: SystemTime, days: u32, now: SystemTime) -> bool {
	now >= closes_at(merged_at, days)
}
