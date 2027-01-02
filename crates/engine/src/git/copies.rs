//! A folder and a branch for each task, apart from those of the person.

use std::{
	collections::HashSet,
	ffi::OsStr,
	fs, io,
	os::unix::ffi::OsStrExt,
	path::{Component, Path, PathBuf},
	sync::{PoisonError, RwLock},
};

use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{GitError, run::Git, snapshots::Snapshot};
use crate::{Readers, replace, untrusted};

/// What is kept of a copy, in a folder of ours in the repository, where no task writes.
const ORIGIN: &str = "astreo.json";
const NOTES: &str = "astreo";
const LARGEST_NOTE: u64 = 64 * 1024;
/// How a folder that is being deleted starts.
const REMOVED: &str = ".removed-";
const LONGEST_NAME: usize = 40;

/// The repository of a project.
#[derive(Clone)]
pub struct Repository {
	pub(super) git: Git,
	/// Where git keeps what all the working folders share.
	pub(super) common: PathBuf,
	/// The project from the root of the repository. Empty when they are the same.
	pub(super) inside: PathBuf,
	name: String,
	/// The folder of Astreo where the copies are. Nothing out of it is ever deleted.
	copies: PathBuf,
}

/// Where a task starts from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
	/// The commit the person has in their folder. What they have without a commit stays there.
	CheckedOut,
	/// The main branch of the project, as new as it is in this computer.
	DefaultBranch,
	/// Another branch, as new as it is in this computer.
	Branch(String),
}

/// The copy of a project where a task works.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkCopy {
	pub root: PathBuf,
	/// Where the project is in it: `root`, but in a repository with many projects.
	pub folder: PathBuf,
	pub branch: String,
	/// The commit it started from.
	pub base: String,
	/// The branch it started from, if it was one.
	pub onto: Option<String>,
}

/// What Astreo writes about a copy. Nothing of it is believed unless it has the shape it must have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Origin {
	pub(super) branch: String,
	pub(super) base: String,
	pub(super) onto: Option<String>,
	inside: PathBuf,
	/// The base its changes are counted from, and the commit it had when that was decided.
	#[serde(default)]
	pub(super) moved: Option<(String, String)>,
}

/// A copy as git knows it.
pub(super) struct Tree {
	pub(super) git: Git,
	pub(super) root: PathBuf,
	/// Where git keeps what is only of this copy.
	pub(super) own: PathBuf,
	/// Where we keep what is only of this copy, which the task can't change.
	pub(super) notes: PathBuf,
	pub(super) origin: Origin,
}

/// A copy is not brought back while one is being deleted: it can be the same one.
static DELETING: RwLock<()> = RwLock::new(());

impl Repository {
	/// The repository where a project is. `copies` is the folder of Astreo for the copies of all
	/// the projects.
	pub fn open(project: &Path, copies: &Path) -> Result<Self, GitError> {
		if !project.is_dir() {
			return Err(GitError::Gone);
		}
		let said = Git::new(project).run([
			"rev-parse",
			"--path-format=absolute",
			"--git-common-dir",
			"--absolute-git-dir",
			"--show-toplevel",
			"--show-prefix",
		])?;
		let mut lines = said.split(|byte| *byte == b'\n').map(OsStr::from_bytes);
		let mut path = || lines.next().map(PathBuf::from).unwrap_or_default();
		let (common, own, root, inside) = (path(), path(), path(), path());
		if !common.is_dir() || !root.is_dir() {
			return Err(GitError::NotARepository);
		}
		let failed = |error: io::Error| GitError::Failed(error.to_string());
		fs::create_dir_all(copies).map_err(failed)?;
		let name = root.file_name().unwrap_or_default().to_string_lossy();
		Ok(Self {
			git: Git::of_repository(project, &common, &own),
			common: common.canonicalize().map_err(failed)?,
			inside,
			name: slug(&name).unwrap_or_else(|| "project".to_owned()),
			copies: copies.canonicalize().map_err(failed)?,
		})
	}

	/// The branch a task would start from, if it is one and not only a commit.
	pub fn branch_of(&self, start: Start) -> Result<Option<String>, GitError> {
		Ok(self.start(start)?.1)
	}

	/// The branches there are, here and in the server as it was last seen, the newest first. Those
	/// of the copies are not among them.
	pub fn branches(&self) -> Result<Vec<String>, GitError> {
		let refs = self.git.run([
			"for-each-ref",
			"--sort=-committerdate",
			"--format=%(refname)%00%(worktreepath)",
			"refs/heads",
			"refs/remotes/origin",
		])?;
		let mut branches: Vec<String> = Vec::new();
		let mut of_copies = HashSet::new();
		for line in String::from_utf8_lossy(&refs).lines() {
			let (name, at) = line.split_once('\0').unwrap_or((line, ""));
			let Some(name) = name
				.strip_prefix("refs/heads/")
				.or_else(|| name.strip_prefix("refs/remotes/origin/"))
				.filter(|name| *name != "HEAD")
			else {
				continue;
			};
			if Path::new(at).starts_with(&self.copies) {
				of_copies.insert(name.to_owned());
			} else if !branches.iter().any(|known| known == name) {
				branches.push(name.to_owned());
			}
		}
		branches.retain(|name| !of_copies.contains(name));
		Ok(branches)
	}

	/// Makes a copy of the project for a task, on a branch of its own.
	pub fn create(&self, title: &str, start: Start) -> Result<WorkCopy, GitError> {
		let (base, onto) = self.start(start)?;
		if !self.inside.as_os_str().is_empty() {
			// A folder that is only inside the repository of another thing, such as one with the
			// person's settings, is not a project of it.
			let mut place = format!("{base}:").into_bytes();
			place.extend(self.inside.as_os_str().as_bytes());
			let place = place.strip_suffix(b"/").unwrap_or(&place);
			let known = self.git.ask([
				OsStr::new("cat-file"),
				OsStr::new("-e"),
				OsStr::from_bytes(place),
			])?;
			known.ok_or(GitError::NotARepository)?;
		}
		let wanted = slug(title).unwrap_or_else(|| "task".to_owned());
		let parent = self.copies.join(&self.name);
		fs::create_dir_all(&parent).map_err(|error| GitError::Failed(error.to_string()))?;
		let mut tries = 0;
		let tree = loop {
			let branch = self.free_name(&wanted, &parent)?;
			let origin = Origin {
				branch: branch.clone(),
				base: base.clone(),
				onto: onto.clone(),
				inside: self.inside.clone(),
				moved: None,
			};
			let root = parent.join(&branch);
			// Who makes the folder has the name, and what is there if something fails is only of this one.
			match fs::create_dir(&root) {
				Err(error) if error.kind() == io::ErrorKind::AlreadyExists && tries < 5 => {
					tries += 1;
					continue;
				}
				made => made?,
			}
			let mut command =
				self.git
					.command(["worktree", "add", "--quiet", "--no-track", "-b"])?;
			command.arg(&branch).arg(&root).arg(&base);
			match self.git.finish(command, &[]) {
				Ok(_) => break self.register(&root, origin)?,
				// Another one took the name in between, and the branch is of that one.
				Err(GitError::Failed(said)) if said.contains("already exists") => {
					_ = fs::remove_dir(&root);
					tries += 1;
					if tries > 5 {
						return Err(GitError::Failed(said));
					}
				}
				Err(error) => {
					_ = self.delete(&root, None);
					let branch = format!("refs/heads/{branch}");
					_ = self.git.ask(["update-ref", "-d", &branch, &base]);
					return Err(error);
				}
			}
		};
		// Of an older copy with the same name.
		self.forget_snapshots(&tree.origin.branch)?;
		self.forget_sent(&tree.origin.branch)?;
		Ok(tree.copy())
	}

	/// The copies there are, without looking at what is in them.
	pub fn copies(&self) -> Result<Vec<WorkCopy>, GitError> {
		Ok(self.trees()?.iter().map(Tree::copy).collect())
	}

	/// Deletes a copy and its branch. It says no when something in it is nowhere else, unless `force`.
	pub fn remove(&self, copy: &WorkCopy, force: bool) -> Result<(), GitError> {
		self.check_place(&copy.root)?;
		let mut tree = self.find(copy)?;
		if tree.is_none() && copy.root.join(".git").is_file() {
			self.recover(copy)?;
			tree = self.find(copy)?;
		}
		if !force {
			let files = match &tree {
				Some(tree) if copy.root.is_dir() => tree.files_without_commit()?,
				_ => 0,
			};
			let head = match &tree {
				Some(tree) => {
					self.git_of(tree)
						.ask(["rev-parse", "-q", "--verify", "HEAD^{commit}"])?
				}
				None => None,
			};
			let commits = self.only_here(copy, head)?;
			if files + commits > 0 {
				return Err(GitError::OnlyHere { files, commits });
			}
		}
		self.delete(&copy.root, tree.as_ref().map(|tree| tree.own.as_path()))?;
		self.forget_snapshots(&copy.branch)?;
		self.forget_sent(&copy.branch)?;
		// It stays when the person has it in another folder.
		self.git.ask(["branch", "--quiet", "-D", &copy.branch])?;
		Ok(())
	}

	/// Deletes the folder of a copy nobody is using. [`Self::recover`] brings it back as it was, without
	/// what git ignores. It says no when there is something else that would not come back, or when it is
	/// not `unused` at the last moment.
	pub fn put_away(&self, copy: &WorkCopy, unused: impl FnOnce() -> bool) -> Result<(), GitError> {
		let _deleting = DELETING.write().unwrap_or_else(PoisonError::into_inner);
		if !unused() {
			return Err(GitError::Busy);
		}
		let tree = self.tree(copy)?;
		let index = tree.index_to_snapshot()?;
		let files = index.left.len() + tree.inner_repositories(&index)?;
		if files > 0 {
			return Err(GitError::OnlyHere { files, commits: 0 });
		}
		self.keep(&tree, &index)?;
		drop(index);
		self.delete(&copy.root, Some(&tree.own))
	}

	/// Brings back what somebody deleted by hand, or was put away: the folder, with what it had at the last
	/// snapshot, or the branch. Says whether something was missing.
	pub fn recover(&self, copy: &WorkCopy) -> Result<bool, GitError> {
		let _bringing = DELETING.read().unwrap_or_else(PoisonError::into_inner);
		self.check_place(&copy.root)?;
		let tree = self.find(copy)?;
		let mut missing = false;
		let branch = format!("refs/heads/{}", copy.branch);
		let tip = match self.commit(&branch)? {
			Some(tip) => tip,
			None => {
				missing = true;
				let tip = self.last_commit(copy, tree.as_ref())?;
				self.move_branch(&copy.branch, &tip, None)?;
				tip
			}
		};
		if !copy.root.is_dir() {
			let last = self.last_snapshot(&copy.branch)?;
			// It can have been at a commit that its branch does not have, as in the middle of a rebase.
			let apart = match &last {
				Some(last)
					if last.branch != branch && !self.git.is_ancestor(&last.head, &tip)? =>
				{
					Some(&last.head)
				}
				_ => None,
			};
			let files = match &last {
				Some(last) => Some(self.files_after(last, apart.unwrap_or(&tip))?),
				None => None,
			};
			let mut command = self
				.git
				.command(["worktree", "add", "--quiet", "--force"])?;
			if apart.is_some() {
				command.arg("--detach");
			}
			command.arg(&copy.root).arg(apart.unwrap_or(&copy.branch));
			self.git.finish(command, &[])?;
			let tree = self.register(&copy.root, self.origin(copy, tree))?;
			if let Some(files) = files {
				let index = tree.index_to_snapshot()?;
				index.run(["read-tree", "--reset", "-u", &files])?;
			}
			return Ok(true);
		}
		match tree {
			Some(tree) => missing |= tree.join()?,
			None => {
				self.adopt(copy)?;
				missing = true;
			}
		}
		Ok(missing)
	}

	/// What a copy had at a snapshot, over the commit where it is now. What was in no commit is put over
	/// the commits that came after, and where both changed the same, both are left to choose between.
	fn files_after(&self, last: &Snapshot, head: &str) -> Result<String, GitError> {
		if last.head == head {
			return Ok(last.id.clone());
		}
		let now = self.git.files_of(head)?;
		let now = (self.git).commit_files(&now, &[&last.head], ("Astreo", ""), "now")?;
		Ok(self.git.merge(&now, &last.id)?.0)
	}

	/// The copy, as git has it. It is an error when its folder is not there.
	pub(super) fn tree(&self, copy: &WorkCopy) -> Result<Tree, GitError> {
		self.check_place(&copy.root)?;
		let tree = self.find(copy)?.ok_or(GitError::Gone)?;
		if copy.root.is_dir() {
			Ok(tree)
		} else {
			Err(GitError::Gone)
		}
	}

	/// The commit of a name, if there is one.
	pub(super) fn commit(&self, name: &str) -> Result<Option<String>, GitError> {
		let name = format!("{name}^{{commit}}");
		self.git.ask(["rev-parse", "-q", "--verify", &name])
	}

	/// A branch of the person as new as it is in this computer: theirs or what came from the server.
	pub(super) fn newest(&self, branch: &str) -> Result<Option<String>, GitError> {
		let local = self.commit(&format!("refs/heads/{branch}"))?;
		let remote = self.commit(&format!("refs/remotes/origin/{branch}"))?;
		Ok(match (local, remote) {
			(Some(local), Some(remote)) if self.git.is_ancestor(&local, &remote)? => Some(remote),
			(local, remote) => local.or(remote),
		})
	}

	pub(super) fn start(&self, start: Start) -> Result<(String, Option<String>), GitError> {
		if let Start::Branch(branch) = start {
			return match self.newest(&branch)? {
				Some(commit) => Ok((commit, Some(branch))),
				None => Err(GitError::Failed(format!("invalid reference: {branch}"))),
			};
		}
		if start == Start::DefaultBranch {
			let server = self
				.git
				.ask(["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])?;
			let server = server.and_then(|name| {
				let name = name.strip_prefix("refs/remotes/origin/")?;
				Some(name.to_owned())
			});
			for branch in server
				.into_iter()
				.chain(["main".to_owned(), "master".to_owned()])
			{
				if let Some(commit) = self.newest(&branch)? {
					return Ok((commit, Some(branch)));
				}
			}
		}
		let commit = self.commit("HEAD")?.ok_or(GitError::NoCommits)?;
		let branch = self.git.ask(["symbolic-ref", "-q", "HEAD"])?;
		let branch = branch.and_then(|name| Some(name.strip_prefix("refs/heads/")?.to_owned()));
		Ok((commit, branch))
	}

	/// A name that no branch and no folder has. `main` and `Main` are the same folder in macOS.
	fn free_name(&self, wanted: &str, parent: &Path) -> Result<String, GitError> {
		let refs = self.git.run([
			"for-each-ref",
			"--format=%(refname)",
			"refs/heads",
			"refs/remotes",
		])?;
		let refs = String::from_utf8_lossy(&refs);
		let mut taken: HashSet<_> = refs
			.lines()
			.filter_map(|name| {
				let name = name.strip_prefix("refs/heads/").or_else(|| {
					let (_, name) = name.strip_prefix("refs/remotes/")?.split_once('/')?;
					Some(name)
				})?;
				// A branch `a/b` is in a folder `a`, where no branch `a` fits.
				Some(name.split('/').next()?.to_lowercase())
			})
			.collect();
		for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
			taken.insert(entry.file_name().to_string_lossy().to_lowercase());
		}
		let mut name = wanted.to_owned();
		let mut number = 2;
		while taken.contains(&name) {
			name = format!("{wanted}-{number}");
			number += 1;
		}
		Ok(name)
	}

	fn trees(&self) -> Result<Vec<Tree>, GitError> {
		let folders = match fs::read_dir(self.common.join("worktrees")) {
			Ok(folders) => folders,
			Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
			Err(error) => return Err(GitError::Failed(error.to_string())),
		};
		let mut trees: Vec<_> = folders
			.flatten()
			.filter_map(|entry| {
				let own = entry.path();
				let origin = Origin::of(&self.notes(&own), &own)?;
				let link = untrusted::read(&own, "gitdir", LARGEST_NOTE).ok()?;
				// Since 2.48 git can write it from its own folder.
				let link = own.join(OsStr::from_bytes(link.trim_ascii_end()));
				let root = resolve(link.parent()?);
				self.check_place(&root).ok()?;
				Some(self.make_tree(root, own, origin))
			})
			.collect();
		trees.sort_by(|a, b| a.root.cmp(&b.root));
		Ok(trees)
	}

	fn find(&self, copy: &WorkCopy) -> Result<Option<Tree>, GitError> {
		let mut trees = self.trees()?.into_iter();
		Ok(trees.find(|tree| tree.origin.branch == copy.branch && tree.root == copy.root))
	}

	fn make_tree(&self, root: PathBuf, own: PathBuf, origin: Origin) -> Tree {
		Tree {
			git: Git::of_copy(&root, &self.common, &own),
			root,
			notes: self.notes(&own),
			own,
			origin,
		}
	}

	fn notes(&self, own: &Path) -> PathBuf {
		self.common
			.join(NOTES)
			.join(own.file_name().unwrap_or_default())
	}

	/// Git in a copy whose folder can be missing.
	fn git_of(&self, tree: &Tree) -> Git {
		Git::of_copy(&tree.root, &self.common, &tree.own).in_folder(&self.common)
	}

	/// Notes what a new copy is, next to what git knows of it.
	fn register(&self, root: &Path, origin: Origin) -> Result<Tree, GitError> {
		let own = self.own_folder(root)?;
		origin.write(&self.notes(&own))?;
		Ok(self.make_tree(root.to_owned(), own, origin))
	}

	/// Where git keeps what is its own of a folder that it just made.
	fn own_folder(&self, root: &Path) -> Result<PathBuf, GitError> {
		let link = untrusted::read(root, ".git", LARGEST_NOTE).map_err(|_| GitError::Gone)?;
		let own = link
			.trim_ascii_end()
			.strip_prefix(b"gitdir: ")
			.ok_or(GitError::Gone)?;
		root.join(OsStr::from_bytes(own))
			.canonicalize()
			.map_err(|_| GitError::Gone)
	}

	/// A folder is ours only when it is `<copies>/<project>/<task>`.
	fn check_place(&self, root: &Path) -> Result<(), GitError> {
		let inside = root
			.strip_prefix(&self.copies)
			.map_err(|_| GitError::Gone)?;
		let mut parts = inside.components();
		let named = |part| matches!(part, Some(Component::Normal(_)));
		if named(parts.next()) && named(parts.next()) && parts.next().is_none() {
			Ok(())
		} else {
			Err(GitError::Gone)
		}
	}

	/// How many commits of a copy are in no other branch, tag or server. Those that reached another
	/// branch as one commit, as servers do when they close a pull request, do not count.
	fn only_here(&self, copy: &WorkCopy, head: Option<String>) -> Result<usize, GitError> {
		let name = format!("refs/heads/{}", copy.branch);
		let tips: Vec<_> = self.commit(&name)?.into_iter().chain(head).collect();
		if tips.is_empty() {
			return Ok(0);
		}
		let exclude = format!("--exclude={name}");
		let mut command = self.git.command(["rev-list", "--count"])?;
		command.args(&tips).args([
			"--not",
			&exclude,
			"--glob=refs/heads",
			"--remotes",
			"--tags",
		]);
		let count = self.git.finish(command, &[])?;
		let count = String::from_utf8_lossy(&count).trim().parse().unwrap_or(0);
		if count == 0 {
			return Ok(0);
		}
		let onto = match &copy.onto {
			Some(branch) => self.newest(branch)?,
			None => None,
		};
		let onto = match onto {
			Some(commit) => commit,
			None => self.start(Start::DefaultBranch)?.0,
		};
		for tip in tips {
			// Only since git 2.38. Without it, all of them count.
			let merged = self.git.ask(["merge-tree", "--write-tree", &onto, &tip])?;
			let same = self.git.ask(["rev-parse", &format!("{onto}^{{tree}}")])?;
			if merged.is_none() || merged != same {
				return Ok(count);
			}
		}
		Ok(0)
	}

	/// Takes the folder away at once and then deletes it, which takes long when it has libraries.
	fn delete(&self, root: &Path, own: Option<&Path>) -> Result<(), GitError> {
		let failed = |error: io::Error| GitError::Failed(error.to_string());
		self.check_place(root)?;
		let parent = root.parent().ok_or(GitError::Gone)?;
		if root.symlink_metadata().is_ok() {
			let name = root.file_name().unwrap_or_default().to_string_lossy();
			let away = parent.join(format!("{REMOVED}{name}-{}", std::process::id()));
			fs::rename(root, away).map_err(failed)?;
		}
		if let Some(own) = own {
			fs::remove_dir_all(own).map_err(failed)?;
			_ = fs::remove_dir_all(self.notes(own));
		}
		// And those that could not be finished another time.
		for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
			if entry.file_name().to_string_lossy().starts_with(REMOVED) {
				let kind = entry.file_type().map_err(failed)?;
				if kind.is_dir() {
					fs::remove_dir_all(entry.path()).map_err(failed)?;
				} else {
					fs::remove_file(entry.path()).map_err(failed)?;
				}
			}
		}
		_ = fs::remove_dir(parent);
		Ok(())
	}

	/// The last commit that is known of a branch that is not there any more.
	fn last_commit(&self, copy: &WorkCopy, tree: Option<&Tree>) -> Result<String, GitError> {
		let from_history = tree.and_then(Tree::last_in_history);
		let from_snapshot = self.last_snapshot(&copy.branch)?.map(|last| last.head);
		let known = [from_history, from_snapshot, Some(copy.base.clone())];
		for commit in known.into_iter().flatten().filter(|name| is_commit(name)) {
			if let Some(commit) = self.commit(&commit)? {
				return Ok(commit);
			}
		}
		Err(GitError::Gone)
	}

	fn origin(&self, copy: &WorkCopy, tree: Option<Tree>) -> Origin {
		tree.map(|tree| tree.origin).unwrap_or_else(|| Origin {
			branch: copy.branch.clone(),
			base: copy.base.clone(),
			onto: copy.onto.clone(),
			inside: copy
				.folder
				.strip_prefix(&copy.root)
				.unwrap_or(Path::new(""))
				.to_owned(),
			moved: None,
		})
	}

	/// Makes git know again a folder that it forgot, without touching what is in it.
	fn adopt(&self, copy: &WorkCopy) -> Result<(), GitError> {
		let failed = |error: io::Error| GitError::Failed(error.to_string());
		let name = copy.root.file_name().unwrap_or_default().to_string_lossy();
		let empty = copy
			.root
			.with_file_name(format!("{REMOVED}{name}-{}", std::process::id()));
		let mut command =
			self.git
				.command(["worktree", "add", "--quiet", "--force", "--no-checkout"])?;
		command.arg(&empty).arg(&copy.branch);
		self.git.finish(command, &[])?;
		let own = self.own_folder(&empty)?;
		self.origin(copy, None).write(&self.notes(&own))?;
		let tree = self.make_tree(copy.root.clone(), own, self.origin(copy, None));
		tree.join()?;
		fs::remove_dir_all(&empty).map_err(failed)?;
		tree.git.run(["reset", "--quiet", "--mixed"])?;
		Ok(())
	}
}

impl Tree {
	fn copy(&self) -> WorkCopy {
		WorkCopy {
			root: self.root.clone(),
			folder: self.root.join(&self.origin.inside),
			branch: self.origin.branch.clone(),
			base: self.origin.base.clone(),
			onto: self.origin.onto.clone(),
		}
	}

	/// Makes the folder and what git knows of it point to each other, which they do not after the
	/// project is moved. Says whether they did not.
	fn join(&self) -> Result<bool, GitError> {
		let link = |path: PathBuf, before: &[u8], to: &Path| -> io::Result<bool> {
			if path.is_dir() || self.points(&path, before, to) {
				return Ok(false);
			}
			let text = [before, to.as_os_str().as_bytes(), b"\n"].concat();
			replace(&path, &text, Readers::Shared).map(|()| true)
		};
		let there = link(self.own.join("gitdir"), b"", &self.root.join(".git"));
		let back = link(self.root.join(".git"), b"gitdir: ", &self.own);
		match (there, back) {
			(Ok(there), Ok(back)) => Ok(there || back),
			(Err(error), _) | (_, Err(error)) => Err(GitError::Failed(error.to_string())),
		}
	}

	fn points(&self, file: &Path, before: &[u8], to: &Path) -> bool {
		let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
			return false;
		};
		let text = untrusted::read(folder, name, LARGEST_NOTE).unwrap_or_default();
		text.trim_ascii_end()
			.strip_prefix(before)
			.zip(Some(folder))
			.is_some_and(|(path, from)| resolve(&from.join(OsStr::from_bytes(path))) == to)
	}
}

impl Origin {
	/// What is noted of a copy. Before it was where its task writes, in `own`: what only says how its
	/// changes are counted is not taken from there, and it is not read there again.
	fn of(notes: &Path, own: &Path) -> Option<Self> {
		Self::read(notes).or_else(|| {
			let mut origin = Self::read(own)?;
			origin.moved = None;
			origin.write(notes).ok()?;
			Some(origin)
		})
	}

	fn read(folder: &Path) -> Option<Self> {
		let text = untrusted::read(folder, ORIGIN, LARGEST_NOTE).ok()?;
		let origin: Self = serde_json::from_slice(&text).ok()?;
		let inside = origin
			.inside
			.components()
			.all(|part| matches!(part, Component::Normal(_)));
		let moved = origin.moved.as_ref();
		let is_sound = inside
			&& is_commit(&origin.base)
			&& is_branch(&origin.branch)
			&& origin.onto.as_deref().is_none_or(is_branch)
			&& moved.is_none_or(|(base, head)| is_commit(base) && is_commit(head));
		is_sound.then_some(origin)
	}

	pub(super) fn write(&self, notes: &Path) -> Result<(), GitError> {
		let text = serde_json::to_vec(self).map_err(|error| GitError::Failed(error.to_string()))?;
		fs::create_dir_all(notes)?;
		// Whole or not at all: for who reads half of it the copy is gone.
		Ok(replace(&notes.join(ORIGIN), &text, Readers::Shared)?)
	}
}

impl Git {
	pub(super) fn is_ancestor(&self, older: &str, newer: &str) -> Result<bool, GitError> {
		let said = self.ask(["merge-base", "--is-ancestor", older, newer])?;
		Ok(said.is_some())
	}
}

/// The same path without links, also when its end is not there.
fn resolve(path: &Path) -> PathBuf {
	if let Ok(path) = path.canonicalize() {
		return path;
	}
	match (path.parent(), path.file_name()) {
		(Some(parent), Some(name)) if !parent.as_os_str().is_empty() => resolve(parent).join(name),
		_ => path.to_owned(),
	}
}

pub(super) fn is_commit(name: &str) -> bool {
	matches!(name.len(), 40 | 64) && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Close enough to what git takes as the name of a branch, and nothing it could take as more.
fn is_branch(name: &str) -> bool {
	let parts_are_sound = name.split('/').all(|part| {
		!part.is_empty()
			&& !part.starts_with('.')
			&& !part.ends_with('.')
			&& !part.ends_with(".lock")
	});
	parts_are_sound
		&& !name.starts_with('-')
		&& !name.contains("..")
		&& !name.contains("@{")
		&& !name
			.chars()
			.any(|c| c.is_control() || c.is_whitespace() || "\\~^:?*[".contains(c))
}

/// A title as the name of a folder and a branch: `Exporta a PDF` is `exporta-a-pdf`.
fn slug(title: &str) -> Option<String> {
	let plain: String = title
		.nfd()
		.filter(|c| !is_combining_mark(*c))
		.flat_map(char::to_lowercase)
		.collect();
	let plain = plain
		.replace('ß', "ss")
		.replace('æ', "ae")
		.replace('œ', "oe")
		.replace('ø', "o")
		.replace('ł', "l");
	let mut name = String::new();
	let words = plain
		.split(|c: char| !c.is_ascii_alphanumeric())
		.filter(|word| !word.is_empty());
	for word in words {
		if name.is_empty() {
			name.push_str(&word[..word.len().min(LONGEST_NAME)]);
		} else if name.len() + 1 + word.len() <= LONGEST_NAME {
			name.push('-');
			name.push_str(word);
		} else {
			break;
		}
	}
	(!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_title_becomes_a_name() {
		let name = |title| slug(title).unwrap_or_default();
		assert_eq!(
			name("Exportar una receta a PDF"),
			"exportar-una-receta-a-pdf"
		);
		assert_eq!(name("  ¿Añadir «niños» & café?  "), "anadir-ninos-cafe");
		assert_eq!(name("../../etc; rm -rf /"), "etc-rm-rf");
		assert_eq!(
			name("Arregla el botón de guardar cuando no hay conexión"),
			"arregla-el-boton-de-guardar-cuando-no"
		);
		assert_eq!(name("料理"), "");
		assert_eq!(name(&"a".repeat(90)).len(), LONGEST_NAME);
	}

	#[test]
	fn only_names_of_branches_are_believed() {
		for name in ["main", "feat/a-b", "ñandú"] {
			assert!(is_branch(name), "{name}");
		}
		for name in [
			"", "-d", "a..b", "a b", "a/", "x.lock", "@{u}", "a:b", "a\n",
		] {
			assert!(!is_branch(name), "{name}");
		}
	}
}
