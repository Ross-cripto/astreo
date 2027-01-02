//! How many lines a task has changed so far.

use std::{
	collections::{HashMap, HashSet},
	fs,
	path::Path,
};

use super::{
	Error, Lines, MOST_BYTES,
	cli::{checked_revision, git, git_told},
};
use crate::browse::main_branch;

/// The lines that are not as in `base`, also those of files git has not been told of.
pub(super) fn lines_since(folder: &Path, base: &str) -> Result<Lines, Error> {
	let base = checked_revision(base)?;
	let changed = git(
		folder,
		&[
			"diff",
			"-z",
			"--numstat",
			"--no-renames",
			"--no-ext-diff",
			"--no-textconv",
			"--end-of-options",
			base,
			"--",
		],
	)?;
	let mut lines = Lines::default();
	for file in String::from_utf8_lossy(&changed).split('\0') {
		// A file that is not text says `-` instead of how many.
		let mut counts = file.split('\t').map(|count| count.parse().unwrap_or(0));
		lines.added += counts.next().unwrap_or(0);
		lines.removed += counts.next().unwrap_or(0);
	}
	let new = git(
		folder,
		&["ls-files", "-z", "--others", "--exclude-standard"],
	)?;
	for path in String::from_utf8_lossy(&new)
		.split('\0')
		.filter(|path| !path.is_empty())
	{
		lines.added += lines_of(&folder.join(path));
	}
	Ok(lines)
}

/// Where the work of a task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fate {
	/// It changed nothing.
	Nothing,
	/// The main branch has it, however it got there.
	InMain,
	/// It is only in the copy of the task.
	Apart,
}

pub(super) fn fate_of(folder: &Path, base: &str) -> Result<Fate, Error> {
	let base = checked_revision(base)?;
	let changed = different_from(folder, base)?;
	let new = git(
		folder,
		&["ls-files", "-z", "--others", "--exclude-standard"],
	)?;
	let new: Vec<&str> = str::from_utf8(&new)
		.map_err(|_| Error::NotFound)?
		.split_terminator('\0')
		.collect();
	if changed.is_empty() && new.is_empty() {
		return Ok(Fate::Nothing);
	}
	let Some((_, main)) = main_branch(folder)? else {
		return Ok(Fate::Apart);
	};
	// Squashed, or done again by hand, main has the same in other commits.
	let missing = different_from(folder, &main)?;
	if changed.is_disjoint(&missing) && has_as_they_are(folder, &main, &new)? {
		return Ok(Fate::InMain);
	}
	// Merged as it was, its files may have gone on changing there.
	let head = git(folder, &["rev-parse", "HEAD"])?;
	let merged = head != git(folder, &["rev-parse", &format!("{base}^{{commit}}")])?
		&& head == git(folder, &["merge-base", "HEAD", &main])?
		&& new.is_empty()
		&& different_from(folder, "HEAD")?.is_empty();
	Ok(if merged { Fate::InMain } else { Fate::Apart })
}

/// Whether a commit has files that git has not been told of in the folder.
fn has_as_they_are(folder: &Path, commit: &str, new: &[&str]) -> Result<bool, Error> {
	if new.is_empty() {
		return Ok(true);
	}
	let paths = new.join("\n").into_bytes();
	let here = git_told(
		folder,
		&["hash-object", "--no-filters", "--stdin-paths"],
		Some(paths),
	)?;
	let there: HashMap<_, _> = git(folder, &["ls-tree", "-r", "-z", commit])?
		.split(|byte| *byte == 0)
		.filter_map(|entry| {
			let (about, path) = str::from_utf8(entry).ok()?.split_once('\t')?;
			Some((path.to_owned(), about.rsplit(' ').next()?.to_owned()))
		})
		.collect();
	let here = str::from_utf8(&here).map_err(|_| Error::NotFound)?.lines();
	Ok(here.clone().count() == new.len()
		&& here
			.zip(new)
			.all(|(id, path)| there.get(*path).is_some_and(|there| there == id)))
}

/// The files of the folder that are not as in `commit`, without those git has not been told of.
fn different_from(folder: &Path, commit: &str) -> Result<HashSet<Vec<u8>>, Error> {
	let changed = git(
		folder,
		&[
			"diff",
			"-z",
			"--name-only",
			"--no-renames",
			"--no-ext-diff",
			"--no-textconv",
			"--end-of-options",
			commit,
			"--",
		],
	)?;
	let paths = changed.split(|byte| *byte == 0);
	Ok(paths
		.filter(|path| !path.is_empty())
		.map(<[u8]>::to_vec)
		.collect())
}

/// The branch the person has in the folder.
pub(super) fn checked_out(folder: &Path) -> Option<String> {
	let name = git(folder, &["symbolic-ref", "-q", "--short", "HEAD"]).ok()?;
	let name = String::from_utf8(name).ok()?;
	Some(name.trim_end().to_owned()).filter(|name| !name.is_empty())
}

fn lines_of(path: &Path) -> u64 {
	// A link could lead to anything of the computer, or to something that never ends.
	let readable =
		fs::symlink_metadata(path).is_ok_and(|found| found.is_file() && found.len() <= MOST_BYTES);
	let content = readable.then(|| fs::read(path).ok()).flatten();
	let Some(content) = content.filter(|content| !content.contains(&0)) else {
		return 0;
	};
	let ends = content.iter().filter(|byte| **byte == b'\n').count();
	let unfinished = content.last().is_some_and(|last| *last != b'\n');
	(ends + usize::from(unfinished)) as u64
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	#[test]
	fn what_has_no_commit_counts_too() {
		let folder = Folder::repository();
		folder.write("kept.txt", "one\ntwo\n");
		folder.write(".gitignore", "built\n");
		folder.commit("start");
		folder.git(&["tag", "start"]);
		folder.write("kept.txt", "one\n2\n3\n");
		folder.commit("more");
		folder.write("kept.txt", "one\n2\n3\n4\n");
		folder.write("new.txt", "a\nb");
		folder.write("image.bin", [0, 10, 10]);
		folder.write("built/out.txt", "a\nb\nc\n");
		assert_eq!(
			lines_since(folder.path(), "start"),
			Ok(Lines {
				added: 5,
				removed: 1
			})
		);
	}

	#[test]
	fn work_ends_in_main_however_it_got_there() {
		let folder = Folder::repository();
		folder.write("kept.txt", "one\n");
		folder.write("other.txt", "one\n");
		folder.commit("start");
		folder.git(&["branch", "-M", "main"]);
		folder.git(&["tag", "start"]);
		folder.git(&["checkout", "-q", "-b", "work"]);
		let fate = || fate_of(folder.path(), "start").unwrap();
		assert_eq!(fate(), Fate::Nothing);
		folder.write("new.txt", "two\n");
		assert_eq!(fate(), Fate::Apart, "not even added");
		folder.git(&["checkout", "-q", "main"]);
		folder.commit("the same there");
		folder.git(&["checkout", "-q", "work"]);
		folder.write("new.txt", "two\n");
		assert_eq!(fate(), Fate::InMain, "without a commit of its own");
		folder.write("kept.txt", "two\n");
		folder.commit("work");
		assert_eq!(fate(), Fate::Apart);

		// The same in another commit, with more on top.
		folder.git(&["checkout", "-q", "main"]);
		folder.git(&["merge", "-q", "--squash", "work"]);
		folder.write("other.txt", "two\n");
		folder.commit("squashed");
		folder.git(&["checkout", "-q", "work"]);
		assert_eq!(fate(), Fate::InMain, "squashed");

		// Merged as it is, and its file changed again later.
		folder.git(&["checkout", "-q", "main"]);
		folder.git(&["reset", "-q", "--hard", "start"]);
		folder.git(&["merge", "-q", "--no-ff", "-m", "merge", "work"]);
		folder.write("kept.txt", "three\n");
		folder.commit("later");
		folder.git(&["checkout", "-q", "work"]);
		assert_eq!(fate(), Fate::InMain, "merged");
		folder.write("kept.txt", "two and a half\n");
		assert_eq!(fate(), Fate::Apart, "with something more");
	}
}
