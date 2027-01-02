//! What leaves of a task in a project of others: one commit that Astreo makes, and no other.
//!
//! Neither its agent nor its code can write in the repository, so all it did is in the files of the
//! copy. What the person sees and what is sent come from the same object, never from the folder, which
//! can change in between.

use std::{ffi::OsString, os::unix::ffi::OsStringExt, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};

use super::{
	GitError, Repository, WorkCopy,
	copies::Tree,
	files::LARGEST,
	reader::between,
	run::Git,
	snapshots::{ONLY_ADDED, added},
};
use crate::{
	Changes,
	others::words,
	project::cli::{RunError, run},
};

const MERGE: Duration = Duration::from_secs(120);
/// So many files are not a change that anybody reads before saying yes to it.
const MOST_FILES: usize = 1000;
const AT_ONCE: usize = 50;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Leaving {
	/// All the files of the project as they would be: a tree of git.
	files: String,
	/// What the commit goes after.
	parents: Vec<String>,
	/// The commit that has all of it, when it arrived before.
	sent: Option<String>,
	pub changes: Arc<Changes>,
	/// The lines that it adds, by file.
	pub adds: Vec<(String, String)>,
	pub unsaid: Vec<(String, Unsaid)>,
}

/// What the lines of a file do not say when they are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unsaid {
	/// It can be started as a program, and before it could not.
	Program,
	/// It is a link to what its only line says.
	Link,
	/// It has letters that are not drawn, or that change the order of the others.
	Letters,
	/// It does not go, because it is too large or a repository of its own.
	StaysOut,
}

#[cfg(feature = "sample")]
impl Leaving {
	pub fn drawn(changes: Arc<Changes>, unsaid: Vec<(String, Unsaid)>) -> Self {
		Self {
			files: String::new(),
			parents: Vec::new(),
			sent: None,
			adds: Vec::new(),
			changes,
			unsaid,
		}
	}
}

impl Repository {
	/// What there is to send of a copy, whose project has `branch` as its main one. With `asked` there
	/// is a pull request with what was sent, and only what came after is told.
	pub(crate) fn what_leaves(
		&self,
		copy: &WorkCopy,
		branch: &str,
		asked: bool,
	) -> Result<Leaving, GitError> {
		let tree = self.tree(copy)?;
		let git = &tree.git;
		let index = tree.index_to_snapshot()?;
		let files = index.line(["write-tree"])?;
		let theirs = git.line(["merge-base", "HEAD", &origin(branch)])?;
		let sent = self.last_sent(copy)?;
		let (parents, has_all) = match &sent {
			None => (vec![theirs.clone()], false),
			Some(sent) if git.is_ancestor(&theirs, sent)? => (vec![sent.clone()], true),
			// What is new of the project goes in too, and is not a change of the person.
			Some(sent) => (vec![sent.clone(), theirs.clone()], false),
		};
		let before = match &sent {
			Some(sent) if asked && has_all => sent,
			_ => &theirs,
		};
		let mut lines = vec!["diff-tree"];
		lines.extend(ONLY_ADDED);
		lines.extend(["-r", before, &files]);
		let adds = added(&git.run(lines)?);
		let is_open = |text: &str| {
			let has = |mark: &str| text.lines().any(|line| line.starts_with(mark));
			has("<<<<<<< ") && has(">>>>>>> ")
		};
		if adds.iter().any(|(_, text)| is_open(text)) {
			return Err(GitError::Unresolved);
		}
		let (changes, mut unsaid) = changes(git, before, &files)?;
		let changes = Arc::new(changes);
		let hides = |text: &str| {
			let text = text.replace("\r\n", "\n");
			words::clean(&text) != text
		};
		let hidden = (adds.iter()).filter(|(file, text)| hides(text) || hides(file));
		unsaid.extend(hidden.map(|(file, _)| (file.clone(), Unsaid::Letters)));
		unsaid.extend((index.left.iter()).map(|file| (file.clone(), Unsaid::StaysOut)));
		let sent = match sent {
			Some(sent) if has_all && git.files_of(&sent)? == files => Some(sent),
			_ => None,
		};
		Ok(Leaving {
			files,
			parents,
			sent,
			changes,
			adds,
			unsaid,
		})
	}

	/// The last commit of a copy that arrived where the person sends things.
	pub(crate) fn last_sent(&self, copy: &WorkCopy) -> Result<Option<String>, GitError> {
		self.git
			.ask(["rev-parse", "-q", "--verify", &sent(&copy.branch)])
	}

	/// It has a name so that it is not lost: the next one goes after it.
	pub(crate) fn note_sent(&self, copy: &WorkCopy, commit: &str) -> Result<(), GitError> {
		self.git
			.run(["update-ref", "--no-deref", &sent(&copy.branch), commit])?;
		Ok(())
	}

	pub(super) fn forget_sent(&self, branch: &str) -> Result<(), GitError> {
		self.git.ask(["update-ref", "-d", &sent(branch)])?;
		Ok(())
	}

	/// The copy has something that did not arrive.
	pub(crate) fn has_unsent(&self, copy: &WorkCopy) -> Result<bool, GitError> {
		let Some(sent) = self.last_sent(copy)? else {
			return Ok(true);
		};
		let tree = self.tree(copy)?;
		Ok(tree.git.files_of(&sent)? != tree.files()?)
	}

	/// Makes the commit to send, or gives the one that was sent if it is the same.
	pub(crate) fn make_commit(
		&self,
		copy: &WorkCopy,
		leaving: &Leaving,
		who: (&str, &str),
		message: &str,
	) -> Result<String, GitError> {
		if let Some(sent) = &leaving.sent {
			return Ok(sent.clone());
		}
		let parents: Vec<_> = leaving.parents.iter().map(String::as_str).collect();
		self.tree(copy)?
			.git
			.commit_files(&leaving.files, &parents, who, message)
	}

	/// Puts in a copy what is new in the main branch of its project. False when there are lines that
	/// somebody has to choose between, which are marked in its files.
	pub(crate) fn catch_up(&self, copy: &WorkCopy, branch: &str) -> Result<bool, GitError> {
		let new = self.git.line([
			"rev-parse",
			"--verify",
			&format!("{}^{{commit}}", origin(branch)),
		])?;
		if self.tree(copy)?.git.is_ancestor(&new, "HEAD")? {
			return Ok(true);
		}
		self.put_in(copy, branch, "HEAD", &new)
	}

	/// The same with what others did, or the person from the page of GitHub, over what was sent.
	pub(crate) fn take_back(
		&self,
		copy: &WorkCopy,
		branch: &str,
		new: &str,
	) -> Result<bool, GitError> {
		let sent = self.last_sent(copy)?.unwrap_or_else(|| "HEAD".into());
		let is_clean = self.put_in(copy, branch, &sent, new)?;
		self.note_sent(copy, new)?;
		Ok(is_clean)
	}

	/// How the copy was before is a snapshot. `after` is the commit that its files come from.
	fn put_in(
		&self,
		copy: &WorkCopy,
		branch: &str,
		after: &str,
		new: &str,
	) -> Result<bool, GitError> {
		let tree = self.tree(copy)?;
		let git = &tree.git;
		let held = tree.hold()?;
		let index = tree.index_to_snapshot()?;
		// What is only here and they have too is one more thing to choose between.
		tree.keep_hidden(&index, new)?;
		self.keep(&tree, &index)?;
		let files = index.line(["write-tree"])?;
		let ours = git.commit_files(&files, &[after], ("Astreo", ""), "ours")?;
		let (files, is_clean) = git.merge(&ours, new)?;
		index.run(["read-tree", "--reset", "-u", &files])?;
		// What is theirs is not told as a change of the task.
		let theirs = git.line(["merge-base", new, &origin(branch)])?;
		let head = git.line(["rev-parse", "--verify", "HEAD^{commit}"])?;
		if tree.is_on_its_branch()? && git.is_ancestor(&head, &theirs)? {
			self.move_branch(&copy.branch, &theirs, Some(&head))?;
			tree.unstage(&index, held, &theirs)?;
		}
		Ok(is_clean)
	}
}

fn origin(branch: &str) -> String {
	format!("refs/remotes/origin/{branch}")
}

fn sent(branch: &str) -> String {
	format!("refs/astreo-sent/{branch}")
}

impl Tree {
	/// All that is in the folder, as a tree of git.
	fn files(&self) -> Result<String, GitError> {
		self.index_to_snapshot()?.line(["write-tree"])
	}
}

impl Git {
	/// All the files with what two commits did, and whether nothing is left to choose between.
	pub(super) fn merge(&self, ours: &str, theirs: &str) -> Result<(String, bool), GitError> {
		let merge = [
			"merge-tree",
			"--write-tree",
			"--no-messages",
			"-z",
			ours,
			theirs,
		];
		let output = run(self.command(merge)?, None, MERGE).map_err(|error| match error {
			RunError::NotFound => GitError::NoGit,
			RunError::TimedOut => GitError::Failed("it took too long".into()),
			RunError::Io(detail) => GitError::Failed(detail),
		})?;
		let is_clean = match output.code {
			Some(0) => true,
			Some(1) => false,
			_ => return Err(GitError::from_git(output.stderr.as_bytes())),
		};
		let files = output.stdout.split(|byte| *byte == 0).next();
		let files = String::from_utf8_lossy(files.unwrap_or_default());
		Ok((files.trim().to_owned(), is_clean))
	}

	pub(super) fn files_of(&self, commit: &str) -> Result<String, GitError> {
		self.line(["rev-parse", "--verify", &format!("{commit}^{{tree}}")])
	}

	/// A commit that no branch has.
	pub(super) fn commit_files(
		&self,
		files: &str,
		parents: &[&str],
		(name, email): (&str, &str),
		message: &str,
	) -> Result<String, GitError> {
		let mut arguments = vec!["commit-tree"];
		arguments.extend(parents.iter().flat_map(|parent| ["-p", parent]));
		arguments.push(files);
		let mut command = self.command(arguments)?;
		for who in ["AUTHOR", "COMMITTER"] {
			command.env(format!("GIT_{who}_NAME"), name);
			command.env(format!("GIT_{who}_EMAIL"), email);
		}
		let id = self.finish(command, message.as_bytes())?;
		Ok(String::from_utf8_lossy(&id).trim().to_owned())
	}
}

/// What changes between two commits or trees, with its lines.
fn changes(
	git: &Git,
	before: &str,
	after: &str,
) -> Result<(Changes, Vec<(String, Unsaid)>), GitError> {
	let said = git.run([
		"diff-tree",
		"-r",
		"-z",
		"--raw",
		"--no-renames",
		"--no-abbrev",
		before,
		after,
	])?;
	let mut parts = said
		.split(|byte| *byte == 0)
		.filter(|part| !part.is_empty());
	let mut files = Vec::new();
	let mut unsaid = Vec::new();
	// `:<old mode> <new mode> <old object> <new object> <what>` and the path.
	while let (Some(about), Some(name)) = (parts.next(), parts.next()) {
		let about = String::from_utf8_lossy(about);
		let mut about = about.split(' ');
		let was = about.next().unwrap_or_default().trim_start_matches(':');
		let kind = match about.next() {
			Some("100755") if was != "100755" => Some(Unsaid::Program),
			Some("120000") => Some(Unsaid::Link),
			_ => None,
		};
		let path = String::from_utf8_lossy(name).into_owned();
		unsaid.extend(kind.map(|kind| (path, kind)));
		let mut object = || {
			let name = about.next().unwrap_or_default();
			(!name.bytes().all(|digit| digit == b'0')).then(|| name.to_owned())
		};
		files.push((OsString::from_vec(name.to_vec()), object(), object()));
	}
	if files.len() > MOST_FILES {
		return Err(GitError::Failed(format!("{} files changed", files.len())));
	}
	let mut changes = Changes::default();
	for some in files.chunks(AT_ONCE) {
		let objects: Vec<String> = some
			.iter()
			.flat_map(|(_, old, new)| [old, new])
			.flatten()
			.cloned()
			.collect();
		let mut objects = git.objects(&objects, LARGEST)?.into_iter().map(Into::into);
		for (name, old, new) in some {
			let old = old.as_ref().and_then(|_| objects.next());
			let new = new.as_ref().and_then(|_| objects.next());
			changes
				.files
				.push(Arc::new(between(name.clone(), old, new)));
		}
	}
	Ok((changes, unsaid))
}

#[cfg(test)]
mod tests {
	use std::fs;

	use super::*;
	use crate::{Start, git::run::STRANGERS, project::testing::Folder};

	struct Trial {
		project: Folder,
		_copies: Folder,
		repository: Repository,
		copy: WorkCopy,
	}

	impl Trial {
		fn new() -> Self {
			let project = Folder::repository();
			project.git(&["config", STRANGERS.0, STRANGERS.1]);
			project.write("a.txt", "one\ntwo\nthree\n");
			project.commit("start");
			project.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
			let copies = Folder::new();
			let repository = Repository::open(project.path(), copies.path()).unwrap();
			let copy = repository.create("Fix", Start::DefaultBranch).unwrap();
			Self {
				project,
				_copies: copies,
				repository,
				copy,
			}
		}

		fn write(&self, name: &str, text: &str) {
			fs::write(self.copy.root.join(name), text).unwrap();
		}

		fn leaves(&self, asked: bool) -> Result<Leaving, GitError> {
			self.repository.what_leaves(&self.copy, "main", asked)
		}

		fn send(&self, leaving: &Leaving) -> String {
			let who = ("Ada", "1+ada@users.noreply.github.com");
			let made = self
				.repository
				.make_commit(&self.copy, leaving, who, "Fix it\n")
				.unwrap();
			self.repository.note_sent(&self.copy, &made).unwrap();
			made
		}

		fn read(&self, name: &str) -> String {
			fs::read_to_string(self.copy.root.join(name)).unwrap()
		}

		fn is_unsent(&self) -> bool {
			self.repository.has_unsent(&self.copy).unwrap()
		}

		/// Something new in the main branch of the project.
		fn moves(&self, text: &str) {
			self.project.write("a.txt", text);
			self.project.commit("theirs");
			self.project
				.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
		}
	}

	fn names(changes: &Changes) -> Vec<&str> {
		changes.files.iter().map(|it| &*it.path).collect()
	}

	#[test]
	fn what_is_seen_is_what_the_commit_has_and_no_file_can_hide_its_lines() {
		let trial = Trial::new();
		trial.write(".gitattributes", "*.txt -diff -text\n");
		trial.write("a.txt", "one\n2\nthree\n");
		trial.write("new.txt", "hidden?\n");
		let leaving = trial.leaves(false).unwrap();
		let seen = &leaving.changes.files;
		let counts: Vec<_> = seen
			.iter()
			.map(|it| (&*it.path, it.added, it.removed))
			.collect();
		assert_eq!(
			counts,
			[(".gitattributes", 1, 0), ("a.txt", 1, 1), ("new.txt", 1, 0)]
		);
		assert!(
			seen.iter()
				.all(|it| it.unshown.is_none() && !it.rows.is_empty())
		);
		assert!(
			leaving
				.adds
				.contains(&("new.txt".into(), "hidden?\n".into()))
		);

		let sent = trial.send(&leaving);
		let git = Git::new(trial.project.path());
		let about = git
			.line(["show", "-s", "--format=%an %ae %cn %ce %P", &sent])
			.unwrap();
		let base = git.line(["rev-parse", "main"]).unwrap();
		let who = "Ada 1+ada@users.noreply.github.com";
		assert_eq!(about, format!("{who} {who} {base}"));
		assert!(!trial.is_unsent());
		// Without a pull request all of it is still to be told, and the same commit has it.
		let again = trial.leaves(false).unwrap();
		assert_eq!(
			(again.changes.files.len(), trial.send(&again)),
			(3, sent.clone())
		);

		trial.write("new.txt", "other\n");
		assert!(trial.is_unsent());
		let next = trial.leaves(true).unwrap();
		assert_eq!(
			(names(&next.changes), next.parents),
			(vec!["new.txt"], vec![sent])
		);
	}

	#[test]
	fn what_is_new_of_the_project_comes_in_and_what_collides_is_to_be_chosen() {
		let trial = Trial::new();
		trial.write("b.txt", "mine\n");
		trial.send(&trial.leaves(false).unwrap());
		trial.moves("one\ntwo\nthree\nfour\n");
		assert!(trial.repository.catch_up(&trial.copy, "main").unwrap());
		assert_eq!(trial.read("a.txt"), "one\ntwo\nthree\nfour\n");
		assert_eq!(trial.read("b.txt"), "mine\n");
		let leaving = trial.leaves(true).unwrap();
		assert_eq!(leaving.parents.len(), 2);
		assert_eq!(
			names(&leaving.changes),
			["b.txt"],
			"what others did is not of the person"
		);
		let seen = trial
			.repository
			.changes(&trial.copy, &Default::default())
			.unwrap();
		assert_eq!(names(&seen), ["b.txt"]);

		trial.write("a.txt", "mine\ntwo\nthree\nfour\n");
		trial.moves("theirs\ntwo\nthree\nfour\n");
		assert!(!trial.repository.catch_up(&trial.copy, "main").unwrap());
		assert!(trial.read("a.txt").contains("<<<<<<< "));
		assert_eq!(trial.leaves(true), Err(GitError::Unresolved));
		trial.write("a.txt", "both\ntwo\nthree\nfour\n");
		assert!(trial.leaves(true).is_ok());
	}

	#[test]
	fn a_file_that_git_ignores_is_not_lost_when_they_bring_one_with_its_name() {
		let trial = Trial::new();
		trial.write(".gitignore", "*.log\n");
		trial.write("debug.log", "mine\n");
		trial.project.write("debug.log", "theirs\n");
		trial.moves("one\ntwo\nthree\nfour\n");
		assert!(!trial.repository.catch_up(&trial.copy, "main").unwrap());
		let both = trial.read("debug.log");
		assert!(
			both.contains("mine\n") && both.contains("theirs\n"),
			"{both}"
		);
		assert_eq!(trial.read("a.txt"), "one\ntwo\nthree\nfour\n");
	}

	#[test]
	fn what_stays_out_is_told() {
		let trial = Trial::new();
		trial.write("b.txt", "goes\n");
		let big = fs::File::create(trial.copy.root.join("video.mov")).unwrap();
		big.set_len(65 * 1024 * 1024).unwrap();
		let leaving = trial.leaves(false).unwrap();
		assert_eq!(names(&leaving.changes), ["b.txt"]);
		assert_eq!(leaving.unsaid, [("video.mov".into(), Unsaid::StaysOut)]);
	}

	#[test]
	fn what_others_did_over_what_was_sent_goes_on_from_there() {
		let trial = Trial::new();
		trial.write("b.txt", "1\n2\n3\n4\n5\n");
		let sent = trial.send(&trial.leaves(false).unwrap());
		trial.project.git(&["checkout", "-q", "--detach", &sent]);
		trial.project.write("b.txt", "1\n2\n3\n4\nfive\n");
		trial.project.commit("from their page");
		let theirs = Git::new(trial.project.path())
			.line(["rev-parse", "HEAD"])
			.unwrap();
		trial.write("b.txt", "one\n2\n3\n4\n5\n");
		assert!(
			trial
				.repository
				.take_back(&trial.copy, "main", &theirs)
				.unwrap()
		);
		assert_eq!(trial.read("b.txt"), "one\n2\n3\n4\nfive\n");
		let next = trial.leaves(true).unwrap();
		assert_eq!(next.parents, [theirs]);
		assert_eq!(next.changes.files[0].added, 1);
	}
}
