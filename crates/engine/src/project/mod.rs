//! What the page of a project shows: its summary, its files and its history.
//!
//! Everything here reads, never writes, and waits for the disk or for `git`: call it through
//! `State::work`, and send what it returns behind an `Arc`.

mod blame;
pub(crate) mod cli;
mod content;
mod first_steps;
mod history;
mod lines;
mod makeup;
mod pages;
mod summary;
mod tree;

#[cfg(test)]
pub(crate) mod testing;

pub use blame::{Blame, BlameCommit, blame};
pub use chrono::{Datelike, NaiveDate as Day};
pub use content::{Content, Encoding, MOST_BYTES, read_file};
use history::last_commit;
pub use history::{Commit, Cursor, FileStat, History, Page, branches, history, line_changes};
pub use makeup::{Language, Makeup, Script, makeup};
pub(crate) use pages::Pages;
use serde::{Deserialize, Serialize};
pub use summary::{
	AgentTokens, ClosedTask, Closing, CommitLines, DayTotals, Finished, Lines, MissingKey, Model,
	Period, Summary, TaskTokens, TaskUse, TasksPage, Use, day_of, summarize,
};
pub use tree::{Tree, TreeEntry};

/// Why something of a project could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
	/// There is no `git` to run.
	NoGit,
	NotARepository,
	/// The repository belongs to another user of the computer, and git does not trust it.
	NotOwned,
	NotFound,
	/// The path leads out of the project's folder.
	Outside,
	TimedOut,
	/// `detail` is what the program said, for a log.
	Failed(String),
}
