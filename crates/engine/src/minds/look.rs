//! What a bot can see of a project. All of it is read here and not in its box, so nothing that could
//! be a key goes in, whatever it asks for.

use std::{
	collections::HashMap,
	env,
	fmt::Write,
	fs,
	path::{Path, PathBuf},
};

use chrono::{DateTime, Local};

use crate::{
	Bot, CodeLine, CodeText, ProjectId,
	limits::{Act, Attempt, Harness, Place, secrets},
	project::{
		Content, Error, History, Tree,
		cli::{checked_revision, git},
		history, read_file,
	},
	syntax,
};

/// A project, for a bot that may read it.
#[derive(Clone, Debug)]
pub(super) struct Ground {
	pub project: ProjectId,
	pub folder: PathBuf,
	/// What holds in it for everybody.
	pub harness: Harness,
	/// Where Astreo has the accounts and the conversations.
	pub data: PathBuf,
}

/// The most lines and letters of one look.
const MOST_LINES: usize = 500;
const MOST_LETTERS: usize = 40_000;
const MOST_FILES: usize = 400;
const MOST_MATCHES: usize = 80;
/// Without git, as many files as can be opened while somebody waits.
const MOST_OPENED: usize = 3000;
/// What is around a line that fails.
const AROUND: u32 = 2;
const BIGGEST_PICTURE: usize = 12 * 1024 * 1024;

const HIDDEN: &str = "[hidden by Astreo: it looks like a password or a key]";

/// The text without what looks like a key, each line in its place.
pub(super) fn hide(text: &str) -> String {
	let mut in_key = false;
	let lines = text.split('\n').map(|line| {
		let begins = line.contains("-----BEGIN ") && line.contains("PRIVATE KEY");
		let hidden = in_key || begins || !secrets(line).is_empty();
		in_key = (in_key || begins) && !line.contains("-----END ");
		if hidden { HIDDEN } else { line }
	});
	lines.collect::<Vec<_>>().join("\n")
}

fn say(error: &Error) -> String {
	match error {
		Error::NotFound => "It is not there.",
		Error::Outside => "It is out of the folder of the project, and you only see what is in it.",
		Error::NotARepository => "The project has no git.",
		Error::NoGit => "There is no git in this computer.",
		Error::NotOwned => "The folder belongs to another user of the computer.",
		Error::TimedOut => "It took too long.",
		Error::Failed(_) => "It could not be read.",
	}
	.into()
}

impl Ground {
	/// Nothing if a bot can read this file, or why not. It does not matter who lets it.
	pub fn closed(&self, path: &str) -> Option<String> {
		let folder = self.folder.canonicalize().unwrap_or(self.folder.clone());
		let full = folder.join(path);
		let home = env::home_dir().unwrap_or_default();
		let accounts = [
			self.data.canonicalize().unwrap_or(self.data.clone()),
			home.join(".claude"),
			home.join(".codex"),
		];
		if accounts.iter().any(|account| full.starts_with(account)) {
			return Some("No bot reads the accounts nor what Astreo keeps.".into());
		}
		let place = Place {
			project: self.project,
			copy: folder.clone(),
			folder,
			home,
			writable: Vec::new(),
			branch: None,
			protected: Vec::new(),
		};
		let attempt = Attempt::Read(path.into());
		let stops = |harness: &Harness| {
			let act = harness.judge(&place, &attempt).act();
			matches!(act, Some(Act::Stop | Act::Ask))
		};
		// What the person made softer for the agents of their tasks is not softer for a bot.
		if stops(&Harness::default()) {
			return Some("That file is where keys are kept, and no bot reads it.".into());
		}
		stops(&self.harness).then(|| "A guardrail of this project does not let it be read.".into())
	}

	/// What is not read from the project is not read from a copy of it either.
	pub fn take_keys_out(&self, copy: &Path) {
		if let Ok(tree) = Tree::read(copy, None) {
			for path in tree.files().filter(|path| self.closed(path).is_some()) {
				_ = fs::remove_file(copy.join(path));
			}
		}
	}

	fn text(&self, path: &str) -> Result<String, String> {
		if let Some(why) = self.closed(path) {
			return Err(why);
		}
		match read_file(&self.folder, None, path).map_err(|error| say(&error))? {
			Content::Text { text, .. } => Ok(hide(&text)),
			Content::Image { .. } => Err("It is a picture: show it with `show_pictures`.".into()),
			Content::Binary { .. } => Err("It is not text.".into()),
			Content::TooBig { .. } => Err("It is too big to be read.".into()),
			Content::Link { .. } => Err("It is a link, and links are not followed.".into()),
			Content::Submodule => Err("It is another repository.".into()),
		}
	}

	fn tree(&self) -> Result<Tree, String> {
		match Tree::read(&self.folder, None) {
			Err(Error::NotARepository | Error::NoGit) => Tree::walk(&self.folder),
			tree => tree,
		}
		.map_err(|error| say(&error))
	}

	pub fn files(&self, find: &str) -> Result<String, String> {
		let words: Vec<String> = find.split_whitespace().map(str::to_lowercase).collect();
		let tree = self.tree()?;
		let fits = |path: &&str| {
			let path = path.to_lowercase();
			words.iter().all(|word| path.contains(word))
		};
		let found: Vec<&str> = tree.files().filter(fits).collect();
		if found.is_empty() {
			return Err("There are no files like that.".into());
		}
		if found.len() <= MOST_FILES {
			return Ok(found.join("\n"));
		}
		// The folders say more than the first files of thousands.
		let mut folders: Vec<(String, usize)> = Vec::new();
		for path in &found {
			let depth = path
				.match_indices('/')
				.nth(1)
				.or(path.rmatch_indices('/').next());
			let folder = depth.map_or("./", |(at, _)| &path[..=at]);
			match folders.last_mut() {
				Some((known, count)) if known == folder => *count += 1,
				_ => folders.push((folder.into(), 1)),
			}
		}
		let mut text = format!(
			"{} files, too many to list. These are the folders; look for a part of the path to see files:\n",
			found.len()
		);
		for (folder, count) in folders.iter().take(MOST_FILES) {
			_ = writeln!(text, "{folder} ({count})");
		}
		Ok(text)
	}

	pub fn read(
		&self,
		path: &str,
		first: Option<u32>,
		last: Option<u32>,
	) -> Result<String, String> {
		let text = self.text(path)?;
		let total = text.lines().count();
		let first = first.unwrap_or(1).max(1) as usize;
		if first > total {
			return Err(format!("The file has {total} lines."));
		}
		let last = last.map_or(usize::MAX, |last| last as usize);
		let mut shown = String::new();
		let mut next = first;
		for (number, line) in (1..).zip(text.lines()).skip(first - 1) {
			if number > last || number >= first + MOST_LINES || shown.len() > MOST_LETTERS {
				break;
			}
			let line: String = line.chars().take(1000).collect();
			_ = writeln!(shown, "{number}\t{line}");
			next = number + 1;
		}
		if next <= total && next <= last {
			_ = writeln!(shown, "[it goes on until line {total}: read from {next}]");
		}
		Ok(shown)
	}

	pub fn search(&self, text: &str, path: Option<&str>) -> Result<String, String> {
		let text = text.trim_matches('\n');
		if text.trim().is_empty() || text.contains(['\n', '\0']) {
			return Err("Look for a text of one line.".into());
		}
		let matches = match self.search_with_git(text, path) {
			Err(Error::NotARepository | Error::NoGit) => self.search_by_hand(text, path)?,
			Err(error) => return Err(say(&error)),
			Ok(matches) => matches,
		};
		let mut shown = String::new();
		let mut closed: HashMap<String, bool> = HashMap::new();
		let mut count = 0;
		for (path, number, line) in matches {
			let is_closed = *(closed.entry(path.clone()))
				.or_insert_with_key(|path| self.closed(path).is_some());
			if is_closed {
				continue;
			}
			if count == MOST_MATCHES {
				shown.push_str("[there are more: look for something narrower]\n");
				break;
			}
			count += 1;
			let line: String = hide(line.trim()).chars().take(240).collect();
			_ = writeln!(shown, "{path}:{number}: {line}");
		}
		if shown.is_empty() {
			return Err("It is not in any file that you can read.".into());
		}
		Ok(shown)
	}

	fn search_with_git(
		&self,
		text: &str,
		path: Option<&str>,
	) -> Result<Vec<(String, u32, String)>, Error> {
		let inside = path.map(|path| format!(":(literal){}", path.trim_end_matches('/')));
		let mut args = vec![
			"grep",
			"-z",
			"-n",
			"-I",
			"-i",
			"-F",
			"--full-name",
			"--untracked",
			"--no-textconv",
			"--max-count=20",
			"-e",
			text,
			"--",
		];
		args.extend(inside.as_deref());
		let found = match git(&self.folder, &args) {
			// This is how it says that there is none.
			Err(Error::Failed(detail)) if detail.is_empty() => Vec::new(),
			found => found?,
		};
		let found = String::from_utf8_lossy(&found);
		let lines = found.lines().filter_map(|line| {
			let mut parts = line.splitn(3, '\0');
			let (path, number) = (parts.next()?, parts.next()?);
			Some((path.into(), number.parse().ok()?, parts.next()?.into()))
		});
		Ok(lines.take(MOST_MATCHES * 4).collect())
	}

	fn search_by_hand(
		&self,
		text: &str,
		inside: Option<&str>,
	) -> Result<Vec<(String, u32, String)>, String> {
		let text = text.to_lowercase();
		let tree = self.tree()?;
		let inside = inside.unwrap_or_default();
		let files = tree
			.files()
			.filter(|path| Path::new(path).starts_with(inside));
		let mut found = Vec::new();
		for path in files.take(MOST_OPENED) {
			let Ok(Content::Text { text: held, .. }) = read_file(&self.folder, None, path) else {
				continue;
			};
			for (number, line) in (1..).zip(held.lines()) {
				if line.to_lowercase().contains(&text) {
					found.push((path.to_owned(), number, line.to_owned()));
				}
			}
			if found.len() > MOST_MATCHES * 4 {
				break;
			}
		}
		Ok(found)
	}

	pub fn history(&self, path: Option<&str>, most: Option<u32>) -> Result<String, String> {
		let most = most.unwrap_or(20).clamp(1, 100) as usize;
		let what = History {
			path,
			..History::default()
		};
		let page = history(&self.folder, what, None, most).map_err(|error| say(&error))?;
		let mut text = String::new();
		for commit in &page.commits {
			let when = DateTime::<Local>::from(commit.when).format("%Y-%m-%d %H:%M");
			_ = writeln!(
				text,
				"{} {when} {}: {} (+{} -{})",
				commit.id.get(..10).unwrap_or(&commit.id),
				commit.author,
				hide(&commit.summary),
				commit.added(),
				commit.removed()
			);
		}
		if text.is_empty() {
			return Err("There are no commits.".into());
		}
		Ok(text)
	}

	pub fn commit(&self, revision: &str) -> Result<String, String> {
		let revision = checked_revision(revision).map_err(|error| say(&error))?;
		let what = History {
			revision: Some(revision),
			..History::default()
		};
		let page = history(&self.folder, what, None, 1).map_err(|error| say(&error))?;
		let commit = page.commits.first().ok_or("There is no such commit.")?;
		let when = DateTime::<Local>::from(commit.when).format("%Y-%m-%d %H:%M");
		let mut text = format!(
			"{when} {}: {}\n{}\n",
			commit.author,
			commit.summary,
			commit.body.trim()
		);
		let args = [
			"show",
			"--format=",
			"-p",
			"-M",
			"--diff-merges=first-parent",
			"--no-ext-diff",
			"--no-textconv",
			"--end-of-options",
			&commit.id,
			"--",
		];
		let patch = git(&self.folder, &args).map_err(|error| say(&error))?;
		let patch = String::from_utf8_lossy(&patch);
		for file in patch.split("\ndiff --git ") {
			let paths = commit.files.iter().filter(|known| {
				let header = file.lines().next().unwrap_or_default();
				header.ends_with(&format!(" b/{}", known.path))
			});
			// A file whose name can't be told is not shown: it could be any.
			let known: Vec<&str> = paths.map(|known| known.path.as_str()).collect();
			if known.is_empty() || known.iter().any(|path| self.closed(path).is_some()) {
				continue;
			}
			_ = writeln!(text, "\n{}", file.trim_start_matches("diff --git "));
			if text.len() > MOST_LETTERS {
				text.push_str("\n[it goes on]");
				break;
			}
		}
		Ok(hide(&text))
	}

	/// The lines around one, as they are shown.
	pub fn lines(&self, path: &str, line: u32) -> Result<Vec<CodeLine>, String> {
		let text = self.text(path)?;
		let colored: Vec<CodeText> = syntax::color(path, &text);
		let (first, last) = (line.saturating_sub(AROUND).max(1), line + AROUND);
		let lines: Vec<CodeLine> = (1..)
			.zip(colored)
			.filter(|(number, _)| (first..=last).contains(number))
			.map(|(number, code)| CodeLine {
				path: path.into(),
				number,
				code,
			})
			.collect();
		if !lines.iter().any(|known| known.number == line) {
			return Err(format!("The file does not have a line {line}."));
		}
		Ok(lines)
	}

	/// A PNG or a JPEG of the project, as it is now.
	pub fn picture(&self, path: &str) -> Result<std::sync::Arc<[u8]>, String> {
		if let Some(why) = self.closed(path) {
			return Err(why);
		}
		match read_file(&self.folder, None, path).map_err(|error| say(&error))? {
			Content::Image { bytes } if bytes.len() > BIGGEST_PICTURE => {
				Err(format!("{path} is too big to be shown."))
			}
			Content::Image { bytes }
				if bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"\xff\xd8\xff") =>
			{
				Ok(bytes)
			}
			_ => Err(format!("{path} is not a PNG nor a JPEG.")),
		}
	}
}

/// The one that is called like that, or has that number.
pub(super) fn named<'a, T>(
	all: impl Iterator<Item = &'a T> + Clone,
	wanted: &str,
	name: impl Fn(&T) -> (&str, i64),
) -> Result<&'a T, &'static str> {
	let wanted = wanted.trim();
	let called: Vec<&T> = all
		.clone()
		.filter(|it| name(it).0.to_lowercase() == wanted.to_lowercase())
		.collect();
	match called[..] {
		[one] => return Ok(one),
		[] => {}
		_ => return Err("There is more than one with that name: say its number."),
	}
	let number = wanted.trim_start_matches('#').parse::<i64>().ok();
	all.into_iter()
		.find(|it| Some(name(it).1) == number)
		.ok_or("There is none called like that.")
}

pub(super) fn bot<'a>(
	bots: &'a [std::sync::Arc<Bot>],
	wanted: &str,
) -> Result<&'a Bot, &'static str> {
	named(bots.iter(), wanted, |bot| (&bot.name, bot.id.0)).map(|bot| &**bot)
}

/// So that what is written for people to read is not as long as its author wants.
pub(super) fn short(text: &str, most: usize) -> String {
	let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
	match text.char_indices().nth(most) {
		Some((end, _)) => format!("{}…", text[..end].trim_end()),
		None => text,
	}
}
