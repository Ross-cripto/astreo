use std::{
	collections::HashMap,
	path::Path,
	sync::Arc,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{
	Content, Error,
	cli::{checked_revision, git},
	read_file,
};

/// Which commit wrote each line of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blame {
	pub commits: Vec<Arc<BlameCommit>>,
	/// One for each line: its place in `commits`, or none for a line nobody has committed.
	pub lines: Vec<Option<u32>>,
}

impl Blame {
	/// Who wrote a line, counting from zero.
	pub fn of(&self, line: usize) -> Option<&Arc<BlameCommit>> {
		let commit = (*self.lines.get(line)?)?;
		self.commits.get(commit as usize)
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameCommit {
	pub id: String,
	pub author: String,
	pub email: String,
	pub when: SystemTime,
	pub summary: String,
}

/// Empty for a file that has no lines to tell of: binary, too big, a link.
pub fn blame(folder: &Path, revision: Option<&str>, path: &str) -> Result<Blame, Error> {
	let Content::Text { text, .. } = read_file(folder, revision, path)? else {
		return Ok(Blame::default());
	};
	let mut args = vec![
		"--literal-pathspecs",
		"blame",
		"--porcelain",
		"--no-textconv",
	];
	if let Some(revision) = revision {
		args.push(checked_revision(revision)?);
	}
	args.extend(["--", path]);
	match git(folder, &args) {
		Ok(output) => Ok(parse(&String::from_utf8_lossy(&output))),
		// A file git has never seen, or a repository without a commit yet.
		Err(Error::Failed(detail))
			if detail.contains("no such path") || detail.contains("no such ref") =>
		{
			Ok(Blame {
				commits: Vec::new(),
				lines: vec![None; text.lines().count()],
			})
		}
		Err(error) => Err(error),
	}
}

fn parse(output: &str) -> Blame {
	let mut blame = Blame::default();
	let mut known: HashMap<&str, Option<u32>> = HashMap::new();
	let mut rows = output.split('\n');
	while let Some(header) = rows.next() {
		let Some((id, _)) = header.split_once(' ') else {
			continue;
		};
		let mut author = "";
		let mut email = "";
		let mut time = 0;
		let mut summary = "";
		// What is said of a commit comes only the first time, before the line itself.
		for row in rows.by_ref() {
			if row.starts_with('\t') {
				break;
			}
			match row.split_once(' ') {
				Some(("author", value)) => author = value,
				Some(("author-mail", value)) => email = value.trim_matches(['<', '>']),
				Some(("author-time", value)) => time = value.parse().unwrap_or(0),
				Some(("summary", value)) => summary = value,
				_ => {}
			}
		}
		let place = *known.entry(id).or_insert_with(|| {
			if id.bytes().all(|byte| byte == b'0') {
				return None;
			}
			blame.commits.push(Arc::new(BlameCommit {
				id: id.to_owned(),
				author: author.to_owned(),
				email: email.to_owned(),
				when: UNIX_EPOCH + Duration::from_secs(time),
				summary: summary.to_owned(),
			}));
			Some(blame.commits.len() as u32 - 1)
		});
		blame.lines.push(place);
	}
	blame
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	#[test]
	fn each_line_knows_its_commit() {
		let project = Folder::repository();
		project.write("a", "one\ntwo\n");
		project.commit("first");
		project.write("a", "one\n2\n");
		project.commit("second");
		project.write("a", "one\n2\nthree\n");
		let blame = blame(project.path(), None, "a").unwrap();
		let summaries: Vec<_> = (0..3)
			.map(|line| blame.of(line).map(|commit| commit.summary.as_str()))
			.collect();
		assert_eq!(summaries, [Some("first"), Some("second"), None]);
		assert_eq!(blame.lines.len(), 3);
	}

	#[test]
	fn a_new_file_has_no_commits() {
		let project = Folder::repository();
		project.write("a", "one\n");
		assert_eq!(blame(project.path(), None, "a").unwrap().lines, vec![None]);
	}
}
