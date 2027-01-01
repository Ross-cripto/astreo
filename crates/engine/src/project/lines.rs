//! How many lines a task has changed so far.

use std::{fs, path::Path};

use super::{
	Error, Lines, MOST_BYTES,
	cli::{checked_revision, git},
};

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
}
