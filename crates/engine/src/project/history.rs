use std::{path::Path, sync::Arc, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::{
	CommitLines, Day, Error,
	cli::{checked_revision, git},
	content::checked_path,
	date, day_of,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
	pub id: String,
	/// More than one for a merge, whose files are what it brought to the first.
	pub parents: Vec<String>,
	pub author: String,
	pub email: String,
	pub when: SystemTime,
	/// Its first line.
	pub summary: String,
	/// The rest of its message, where trailers are.
	pub body: String,
	pub files: Vec<FileStat>,
}

impl Commit {
	pub fn added(&self) -> u64 {
		self.files.iter().filter_map(|file| file.added).sum()
	}

	pub fn removed(&self) -> u64 {
		self.files.iter().filter_map(|file| file.removed).sum()
	}
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
	/// From the top of the repository, with `/`.
	pub path: String,
	/// What it was called before, if the commit renamed it.
	pub from: Option<String>,
	/// None for a file that is not text.
	pub added: Option<u64>,
	pub removed: Option<u64>,
}

/// What history to read.
#[derive(Clone, Copy, Debug, Default)]
pub struct History<'a> {
	/// A branch or a commit; where the folder is now, if not said.
	pub revision: Option<&'a str>,
	/// Only the commits that changed this file, also under the names it had before.
	pub path: Option<&'a str>,
}

/// Where the next page starts. It holds to the commit the first page started at, so commits made
/// meanwhile do not move the pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
	tip: String,
	skip: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
	/// The newest first.
	pub commits: Vec<Arc<Commit>>,
	pub next: Option<Cursor>,
}

const FORMAT: &str = "--format=%x01%H%x00%P%x00%an%x00%ae%x00%ct%x00%s%x00%b";

/// Up to `limit` commits, from `after` on.
pub fn history(
	folder: &Path,
	what: History,
	after: Option<&Cursor>,
	limit: usize,
) -> Result<Page, Error> {
	let (tip, skip) = match after {
		Some(cursor) => (cursor.tip.clone(), cursor.skip),
		None => match resolve(folder, what.revision)? {
			Some(tip) => (tip, 0),
			None => return Ok(Page::default()),
		},
	};
	// git skips before it follows renames, so following one file it is skipped here.
	let (git_skip, here_skip) = match what.path {
		Some(_) => (0, skip),
		None => (skip, 0),
	};
	let most = format!("-n{}", here_skip + limit + 1);
	let skipped = format!("--skip={git_skip}");
	let mut args = vec![
		"log",
		"-z",
		"--numstat",
		"-M",
		"--diff-merges=first-parent",
		"--no-ext-diff",
		"--no-textconv",
		FORMAT,
		&most,
		&skipped,
	];
	if what.path.is_some() {
		args.push("--follow");
	}
	args.extend(["--end-of-options", &tip, "--"]);
	if let Some(path) = what.path {
		checked_path(path)?;
		args.push(path);
	}
	let mut commits = parse(&git(folder, &args)?);
	commits.drain(..here_skip.min(commits.len()));
	let more = commits.len() > limit;
	commits.truncate(limit);
	Ok(Page {
		commits: commits.into_iter().map(Arc::new).collect(),
		next: more.then(|| Cursor {
			tip,
			skip: skip + limit,
		}),
	})
}

/// The lines each commit changed from `since` on, for the summary. Merges are left out, so no line
/// counts twice.
pub fn line_changes(
	folder: &Path,
	revision: Option<&str>,
	since: Option<Day>,
) -> Result<Vec<CommitLines>, Error> {
	let Some(tip) = resolve(folder, revision)? else {
		return Ok(Vec::new());
	};
	// A day before, for whoever committed in another time zone; the days are told apart below.
	let from = since
		.and_then(|day| day.pred_opt())
		.map(|day| format!("--since={day}T00:00:00"));
	let mut args = vec![
		"log",
		"-z",
		"--numstat",
		"--no-renames",
		"--no-merges",
		"--no-ext-diff",
		"--no-textconv",
		FORMAT,
	];
	if let Some(from) = &from {
		args.push(from);
	}
	// In a repository with many projects, only what is of this one.
	args.extend(["--end-of-options", &tip, "--", "."]);
	let commits = parse(&git(folder, &args)?);
	Ok(commits
		.into_iter()
		.map(|commit| CommitLines {
			day: day_of(commit.when),
			files: commit.files,
		})
		.filter(|commit| since.is_none_or(|since| commit.day >= since))
		.collect())
}

/// The local branches, the one used last first.
pub fn branches(folder: &Path) -> Result<Vec<String>, Error> {
	let listed = git(
		folder,
		&[
			"for-each-ref",
			"--sort=-committerdate",
			"--format=%(refname:strip=2)",
			"refs/heads",
		],
	)?;
	Ok(String::from_utf8_lossy(&listed)
		.lines()
		.map(str::to_owned)
		.collect())
}

/// When the last commit was made, without reading what it changed.
pub(super) fn last_commit(folder: &Path) -> Result<Option<SystemTime>, Error> {
	let Some(tip) = resolve(folder, None)? else {
		return Ok(None);
	};
	let said = git(
		folder,
		&["log", "-n1", "--format=%ct", "--end-of-options", &tip],
	)?;
	let seconds = String::from_utf8_lossy(&said).trim().parse().ok();
	Ok(seconds.map(date))
}

/// The commit a revision stands for, or none in a repository without commits.
fn resolve(folder: &Path, revision: Option<&str>) -> Result<Option<String>, Error> {
	let name = format!(
		"{}^{{commit}}",
		checked_revision(revision.unwrap_or("HEAD"))?
	);
	match git(
		folder,
		&[
			"rev-parse",
			"--verify",
			"--quiet",
			"--end-of-options",
			&name,
		],
	) {
		Ok(id) => Ok(Some(String::from_utf8_lossy(&id).trim().to_owned())),
		// `--quiet` fails without a word when there is no such commit.
		Err(Error::Failed(detail)) if detail.is_empty() && revision.is_none() => Ok(None),
		Err(Error::Failed(detail)) if detail.is_empty() => Err(Error::NotFound),
		Err(error) => Err(error),
	}
}

/// Reads `git log -z --numstat` with [`FORMAT`]: seven fields of the commit, then its files.
fn parse(output: &[u8]) -> Vec<Commit> {
	let mut fields = output
		.split(|byte| *byte == 0)
		.map(|field| String::from_utf8_lossy(field).into_owned())
		.peekable();
	let mut commits = Vec::new();
	while let Some(first) = fields.next() {
		let Some(id) = first.trim_start_matches('\n').strip_prefix('\x01') else {
			continue;
		};
		let id = id.to_owned();
		let mut field = || fields.next().unwrap_or_default();
		let parents = field().split_whitespace().map(str::to_owned).collect();
		let author = field();
		let email = field();
		let time = field().parse().unwrap_or(0);
		let summary = field();
		let body = field().trim_end().to_owned();
		let mut files = Vec::new();
		while let Some(next) = fields.peek() {
			if next.trim_start_matches('\n').starts_with('\x01') {
				break;
			}
			let stat = fields.next().unwrap_or_default();
			let mut parts = stat.trim_start_matches('\n').splitn(3, '\t');
			let (Some(added), Some(removed), Some(path)) =
				(parts.next(), parts.next(), parts.next())
			else {
				continue;
			};
			// A rename has its two names in the fields that follow.
			let (from, path) = if path.is_empty() {
				let from = fields.next();
				(from, fields.next().unwrap_or_default())
			} else {
				(None, path.to_owned())
			};
			files.push(FileStat {
				path,
				from,
				added: added.parse().ok(),
				removed: removed.parse().ok(),
			});
		}
		commits.push(Commit {
			id,
			parents,
			author,
			email,
			when: date(time),
			summary,
			body,
			files,
		});
	}
	commits
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	fn summaries(page: &Page) -> Vec<&str> {
		page.commits
			.iter()
			.map(|commit| commit.summary.as_str())
			.collect()
	}

	#[test]
	fn a_date_that_no_calendar_has_is_the_first_day() {
		for seconds in [u64::MAX, 1 << 62, 9_000_000_000_000] {
			assert_eq!(day_of(date(seconds)), day_of(date(0)));
		}
	}

	fn project() -> Folder {
		let project = Folder::repository();
		project.write("old name", "1\n2\n3\n4\n5\n6\n");
		project.commit("first");
		project.git(&["mv", "old name", "new name"]);
		project.commit("rename");
		project.write("new name", "1\n2\n3\n4\n5\nsix\n7\n");
		project.write("image", [0, 1, 2]);
		project.commit("change\n\nWhy.\n\nTask: 4");
		project.git(&["commit", "-q", "--allow-empty", "-m", "empty"]);
		project
	}

	#[test]
	fn pages_have_the_files_and_counts_of_each_commit() {
		let project = project();
		let first = history(project.path(), History::default(), None, 2).unwrap();
		assert_eq!(summaries(&first), ["empty", "change"]);
		assert!(first.commits[0].files.is_empty());
		let change = &first.commits[1];
		assert_eq!((change.added(), change.removed()), (2, 1));
		assert_eq!(change.files.len(), 2);
		assert_eq!(change.files[0].added, None);
		assert_eq!(change.body, "Why.\n\nTask: 4");
		assert_eq!(change.author, "Ana");

		// A commit made between two pages does not move the second.
		project.git(&["commit", "-q", "--allow-empty", "-m", "later"]);
		let second = history(project.path(), History::default(), first.next.as_ref(), 2).unwrap();
		assert_eq!(summaries(&second), ["rename", "first"]);
		assert_eq!(second.commits[0].files[0].from.as_deref(), Some("old name"));
		assert_eq!(second.next, None);
	}

	#[test]
	fn the_history_of_one_file_follows_its_names() {
		let project = project();
		let what = History {
			path: Some("new name"),
			..History::default()
		};
		let first = history(project.path(), what, None, 2).unwrap();
		assert_eq!(summaries(&first), ["change", "rename"]);
		let second = history(project.path(), what, first.next.as_ref(), 2).unwrap();
		assert_eq!(summaries(&second), ["first"]);
		assert_eq!(second.next, None);
	}

	#[test]
	fn a_repository_without_commits_has_no_history() {
		let project = Folder::repository();
		assert_eq!(
			history(project.path(), History::default(), None, 10),
			Ok(Page::default())
		);
		assert_eq!(line_changes(project.path(), None, None), Ok(Vec::new()));
	}
}
