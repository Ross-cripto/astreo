//! Where the files and the commits that are looked at are.

use std::{
	ffi::OsStr,
	os::unix::ffi::OsStrExt,
	path::{Path, PathBuf},
};

use crate::project::{Error, cli::git};

/// What the engine knows of a place before looking at the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Source {
	pub(super) folder: PathBuf,
	/// The one a task works on, in the folder that has it.
	pub(super) branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
	/// The project, in the folder whose files are looked at.
	pub(super) folder: PathBuf,
	/// The top of its repository, from where commits name their files. None without git.
	pub(super) top: Option<PathBuf>,
	pub(super) branch: Option<String>,
	/// What the files are read from. None to read them from the disk.
	pub(super) commit: Option<String>,
	/// The last commit. None before the first one.
	pub(super) tip: Option<String>,
	/// The commit that says what is new and what changed.
	pub(super) base: Option<String>,
	/// The main branch, as new as it is in this computer.
	pub(super) main: Option<String>,
}

impl Place {
	pub(super) fn find(source: &Source, branch: Option<&str>) -> Result<Self, Error> {
		if !source.folder.is_dir() {
			return Err(Error::NotFound);
		}
		let top = match line(&source.folder, &["rev-parse", "--show-toplevel"]) {
			Ok(top) => PathBuf::from(top),
			Err(Error::NotARepository) => return Ok(Self::without_git(&source.folder)),
			Err(error) => return Err(error),
		};
		let mut place = Self {
			top: Some(top),
			..Self::without_git(&source.folder)
		};
		if let Some(branch) = &source.branch
			&& branch_of(&place.folder)?.as_ref() != Some(branch)
		{
			match copy_of(&source.folder, branch)? {
				Some((folder, top)) => (place.folder, place.top) = (folder, Some(top)),
				// It has no folder, but what was committed in it is still here.
				None => place.look_at(branch)?,
			}
		}
		if let Some(branch) = branch {
			place.commit = None;
			if branch_of(&place.folder)?.as_deref() != Some(branch) {
				place.look_at(branch)?;
			}
		}
		if place.commit.is_none() {
			place.branch = branch_of(&place.folder)?;
			place.tip = commit(&place.folder, "HEAD")?;
		}
		place.find_base()?;
		Ok(place)
	}

	fn without_git(folder: &Path) -> Self {
		Self {
			folder: folder.to_owned(),
			top: None,
			branch: None,
			commit: None,
			tip: None,
			base: None,
			main: None,
		}
	}

	/// Looks at a branch that no folder has. One that is gone leaves the folder as it is.
	fn look_at(&mut self, branch: &str) -> Result<(), Error> {
		self.commit = commit(&self.folder, &format!("refs/heads/{branch}"))?;
		if self.commit.is_some() {
			self.branch = Some(branch.to_owned());
			self.tip.clone_from(&self.commit);
		}
		Ok(())
	}

	fn find_base(&mut self) -> Result<(), Error> {
		let Some(tip) = &self.tip else {
			return Ok(());
		};
		self.base = Some(tip.clone());
		let Some((name, main)) = main_branch(&self.folder)? else {
			return Ok(());
		};
		if self.branch.as_ref() != Some(&name)
			&& let Some(base) = ask(&self.folder, &["merge-base", &main, tip])?
		{
			self.base = Some(base);
		}
		self.main = Some(main);
		Ok(())
	}
}

fn line(folder: &Path, args: &[&str]) -> Result<String, Error> {
	let said = git(folder, args)?;
	let said = said.strip_suffix(b"\n").unwrap_or(&said);
	Ok(String::from_utf8_lossy(said).into_owned())
}

/// A question that git answers with nothing when it is a no.
fn ask(folder: &Path, args: &[&str]) -> Result<Option<String>, Error> {
	match line(folder, args) {
		Ok(said) => Ok(Some(said).filter(|said| !said.is_empty())),
		Err(Error::Failed(detail)) if detail.is_empty() => Ok(None),
		Err(error) => Err(error),
	}
}

fn commit(folder: &Path, name: &str) -> Result<Option<String>, Error> {
	let name = format!("{name}^{{commit}}");
	ask(folder, &["rev-parse", "-q", "--verify", &name])
}

fn branch_of(folder: &Path) -> Result<Option<String>, Error> {
	let name = ask(folder, &["symbolic-ref", "-q", "HEAD"])?;
	Ok(name.and_then(|name| Some(name.strip_prefix("refs/heads/")?.to_owned())))
}

/// The name of the main branch and its last commit, which can be on the server's side.
pub(crate) fn main_branch(folder: &Path) -> Result<Option<(String, String)>, Error> {
	let server = ask(folder, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])?;
	let server = server.and_then(|name| {
		let name = name.strip_prefix("refs/remotes/origin/")?;
		Some(name.to_owned())
	});
	let usual = ["main", "master"].map(str::to_owned);
	for name in server.into_iter().chain(usual) {
		let local = commit(folder, &format!("refs/heads/{name}"))?;
		let remote = commit(folder, &format!("refs/remotes/origin/{name}"))?;
		let newest = match (local, remote) {
			(Some(local), Some(remote)) => {
				let common = ask(folder, &["merge-base", &local, &remote])?;
				Some(if common.as_ref() == Some(&local) {
					remote
				} else {
					local
				})
			}
			(local, remote) => local.or(remote),
		};
		if let Some(newest) = newest {
			return Ok(Some((name, newest)));
		}
	}
	Ok(None)
}

/// The folder that has a branch, with the project in it and the top of it.
fn copy_of(project: &Path, branch: &str) -> Result<Option<(PathBuf, PathBuf)>, Error> {
	let inside = line(project, &["rev-parse", "--show-prefix"])?;
	let listed = git(project, &["worktree", "list", "--porcelain", "-z"])?;
	let wanted = format!("branch refs/heads/{branch}");
	let mut top = None;
	for entry in listed.split(|byte| *byte == 0) {
		if let Some(path) = entry.strip_prefix(b"worktree ") {
			top = Some(PathBuf::from(OsStr::from_bytes(path)));
		} else if entry == wanted.as_bytes()
			&& let Some(top) = top.take()
		{
			let folder = if inside.is_empty() {
				top.clone()
			} else {
				top.join(&inside)
			};
			return Ok(folder.is_dir().then_some((folder, top)));
		}
	}
	Ok(None)
}
