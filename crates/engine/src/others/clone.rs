//! The repository of a project of others in this computer. It is made by hand and not with `git clone`,
//! so that from the first moment nothing that it brings can run.

use std::{
	fs,
	io::{self, BufRead, BufReader},
	os::unix::process::CommandExt,
	path::{Path, PathBuf},
	process::Stdio,
	time::Duration,
};

use super::stop::Stop;
use crate::{
	GitError,
	computer::{Apart, watched},
	forge::{Listing, Slug},
	git::run::{Git, STRANGERS},
};

pub(super) const BRING: Duration = Duration::from_secs(30 * 60);
/// A task that starts does not wait more than this for what is new.
const REFRESH: Duration = Duration::from_secs(60);
pub(super) const SPREAD: Duration = Duration::from_secs(10 * 60);
/// Listing what a commit has.
const LISTS: Duration = Duration::from_secs(2 * 60);

/// Of one larger than this, only the last part of its history is brought.
const LARGE: u64 = 300 << 20;
const LAST: &str = "--depth=200";

/// What can be in a commit. A few files that repeat each other can be more than any disk once they are
/// written, and that is known before writing them.
const MOST_FILES: usize = 1_000_000;
const MOST_BYTES: u64 = 20 << 30;

/// Where what arrives waits until it is known what it is.
const ARRIVED: &str = "refs/astreo/arrived";

/// What its repository says to any git, also to the one that the person opens there by hand.
pub(super) const SETTINGS: &[(&str, &str)] = &[
	STRANGERS,
	("core.hooksPath", "/dev/null"),
	("core.fsmonitor", "false"),
	("core.protectHFS", "true"),
	("core.protectNTFS", "true"),
	("submodule.recurse", "false"),
	("fetch.fsckObjects", "true"),
	// Mistakes of old programs, which are in many projects and harm nobody.
	("fetch.fsck.zeroPaddedFilemode", "ignore"),
	("fetch.fsck.badTimezone", "ignore"),
	("fetch.fsck.missingSpaceBeforeDate", "ignore"),
	("fetch.fsck.missingSpaceBeforeEmail", "ignore"),
	("fetch.fsck.missingTaggerEntry", "ignore"),
	("fetch.fsck.badDateOverflow", "ignore"),
];

/// Where the repository of each project is, by its name there. Theirs does not tell capitals apart.
pub(super) fn place(folder: &Path, slug: &Slug) -> PathBuf {
	folder
		.join(slug.owner.to_lowercase())
		.join(slug.name.to_lowercase())
}

/// Brings a project, or only what is new if it was here. It is there whole or not at all.
pub(super) fn bring(folder: &Path, listing: &Listing, stop: &Stop) -> Result<PathBuf, GitError> {
	let place = place(folder, &listing.slug);
	if place.join(".git").is_dir() {
		arrive(&place, &listing.default_branch, None, BRING, stop)?;
		return Ok(place);
	}
	let failed = |error: io::Error| GitError::Failed(error.to_string());
	// No owner has a name that starts with a dot.
	let half = folder
		.join(".half")
		.join(listing.slug.to_string().to_lowercase());
	_ = fs::remove_dir_all(&half);
	let made = begin(&half, listing, stop).and_then(|()| {
		fs::create_dir_all(place.parent().unwrap_or(folder)).map_err(failed)?;
		fs::rename(&half, &place).map_err(failed)
	});
	_ = fs::remove_dir_all(&half);
	// Another one can be on its way in there.
	for folder in half.ancestors().skip(1).take(2) {
		_ = fs::remove_dir(folder);
	}
	made.map(|()| place)
}

fn begin(half: &Path, listing: &Listing, stop: &Stop) -> Result<(), GitError> {
	fs::create_dir_all(half).map_err(|error| GitError::Failed(error.to_string()))?;
	let git = Git::new(half);
	git.run(["init", "--quiet", "--template=", "--initial-branch=astreo"])?;
	for (key, value) in SETTINGS {
		git.run(["config", key, value])?;
	}
	let url = format!("https://github.com/{}", listing.slug);
	git.run(["config", "remote.origin.url", &url])?;
	let last = (listing.size > LARGE).then_some(LAST);
	arrive(half, &listing.default_branch, last, BRING, stop)
}

/// Brings what is new of a project, if it can be reached. A task starts from the last there is.
pub(crate) fn refresh(place: &Path, branch: &str) {
	_ = arrive(place, branch, None, REFRESH, &Stop::default());
}

/// Brings a commit of a branch of the copy of the person, where others can have added to it.
pub(crate) fn take(place: &Path, fork: &Slug, branch: &str, commit: &str) -> Result<(), GitError> {
	add_fork(place, fork)?;
	let wanted = format!("+refs/heads/{branch}:refs/remotes/fork/{branch}");
	let mut fetch = vec!["fetch", "--quiet", "--no-tags", "--no-recurse-submodules"];
	fetch.extend(["--end-of-options", "fork", &wanted]);
	Stop::default().wait(Git::going_out(place).command(fetch)?, REFRESH)?;
	fits(&Git::new(place), commit)
}

/// Notes where the copy of the person is, which is where what they send goes.
pub(crate) fn add_fork(place: &Path, fork: &Slug) -> Result<(), GitError> {
	let git = Git::new(place);
	let url = format!("https://github.com/{fork}");
	git.run(["config", "remote.fork.url", &url])?;
	git.run(["config", "remote.pushDefault", "fork"])?;
	Ok(())
}

/// Brings the main branch and leaves the folder as it is there.
fn arrive(
	place: &Path,
	branch: &str,
	last: Option<&str>,
	most: Duration,
	stop: &Stop,
) -> Result<(), GitError> {
	let git = Git::new(place);
	let theirs = format!("refs/heads/{branch}");
	if branch.starts_with('-') || git.ask(["check-ref-format", &theirs])?.is_none() {
		return Err(GitError::Failed(format!("{branch:?} is not a branch")));
	}
	let wanted = format!("+{theirs}:{ARRIVED}");
	let mut fetch = vec!["fetch", "--quiet", "--no-tags", "--no-recurse-submodules"];
	fetch.extend(last);
	fetch.extend(["--end-of-options", "origin", &wanted]);
	stop.wait(Git::going_out(place).command(fetch)?, most)?;
	let commit = git.line(["rev-parse", "--verify", &format!("{ARRIVED}^{{commit}}")])?;
	fits(&git, &commit)?;
	let known = format!("refs/remotes/origin/{branch}");
	git.run(["update-ref", "--no-deref", &known, &commit])?;
	git.run(["symbolic-ref", "refs/remotes/origin/HEAD", &known])?;
	if is_of_the_person(&git)? {
		return Ok(());
	}
	stop.wait(
		git.command(["checkout", "--quiet", "--detach", &commit, "--"])?,
		SPREAD,
	)
}

/// One that is where the person works is on a branch, and its files are not touched.
fn is_of_the_person(git: &Git) -> Result<bool, GitError> {
	Ok(git.ask(["symbolic-ref", "--quiet", "HEAD"])?.is_some()
		&& (git.ask(["rev-parse", "--verify", "--quiet", "HEAD"])?).is_some())
}

/// Says no to what has to stay out of this computer.
pub(super) fn fits(git: &Git, commit: &str) -> Result<(), GitError> {
	weigh(git, commit, MOST_FILES, MOST_BYTES)
}

/// Says no to a commit that does not fit in a computer.
fn weigh(git: &Git, commit: &str, files: usize, bytes: u64) -> Result<(), GitError> {
	let failed = |error: io::Error| GitError::Failed(error.to_string());
	let mut command = git.command(["ls-tree", "-r", "-l", "-z", "--end-of-options", commit])?;
	command.stdin(Stdio::null()).stderr(Stdio::null());
	command.stdout(Stdio::piped()).process_group(0);
	let mut child = command.apart().spawn().map_err(failed)?;
	let listed = child.stdout.take().into_iter();
	let mut so_far = (0, 0_u64);
	let mut fits = true;
	let read = || {
		// `<mode> <kind> <name> <size>`, a tab and the path.
		for entry in listed.flat_map(|listed| BufReader::new(listed).split(0)) {
			let entry = entry?;
			let about = entry
				.split(|byte| *byte == b'\t')
				.next()
				.unwrap_or_default();
			let size = String::from_utf8_lossy(about);
			let size = size
				.split_whitespace()
				.last()
				.and_then(|it| it.parse().ok());
			so_far = (so_far.0 + 1, so_far.1.saturating_add(size.unwrap_or(0)));
			if so_far.0 > files || so_far.1 > bytes {
				fits = false;
				break;
			}
		}
		io::Result::Ok(())
	};
	let read = watched(&child, LISTS, read);
	_ = child.kill();
	_ = child.wait();
	read.and_then(|read| read).map_err(failed)?;
	fits.then_some(())
		.ok_or_else(|| GitError::Failed("its files do not fit in this computer".into()))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::project::testing::Folder;

	/// A project whose address is, for the git of this person, a folder of this computer.
	fn theirs(place: &Path) -> (Folder, Listing) {
		let project = Folder::repository();
		project.write("leeme.txt", "uno\n");
		std::os::unix::fs::symlink("/etc", project.path().join("fuera")).unwrap();
		project.commit("one");
		let here = project.path().display();
		let config = format!("[url \"{here}\"]\n\tinsteadOf = https://github.com/Trazos/trazos\n");
		fs::write(place.join("person.gitconfig"), config).unwrap();
		let listing = Listing::of_test(crate::forge::slug("Trazos/trazos").unwrap());
		(project, listing)
	}

	#[test]
	fn it_is_brought_without_running_anything_and_again_only_what_is_new() {
		let here = tempfile::tempdir().unwrap();
		let (project, listing) = theirs(here.path());
		let folder = here.path().join("others");
		let place = bring(&folder, &listing, &Stop::default()).unwrap();
		assert_eq!(place, folder.join("trazos/trazos"));
		assert_eq!(
			fs::read_to_string(place.join("leeme.txt")).unwrap(),
			"uno\n"
		);
		let hooks = place.join(".git/hooks");
		assert!(!hooks.exists());
		assert_eq!(
			fs::read_dir(&folder).unwrap().count(),
			1,
			"nothing is left half done"
		);

		project.write("leeme.txt", "dos\n");
		project.commit("two");
		refresh(&place, "main");
		assert_eq!(
			fs::read_to_string(place.join("leeme.txt")).unwrap(),
			"dos\n"
		);
		let repository = crate::Repository::open(&place, &here.path().join("copies")).unwrap();
		let copy = repository.create("Arreglo", crate::Start::DefaultBranch);
		let copy = copy.unwrap();
		assert_eq!(copy.onto.as_deref(), Some("main"));
		assert_eq!(
			fs::read_to_string(copy.root.join("leeme.txt")).unwrap(),
			"dos\n"
		);

		add_fork(&place, &crate::forge::slug("ada/trazos").unwrap()).unwrap();
		let remotes = Git::new(&place).run(["remote"]).unwrap();
		assert_eq!(remotes, b"fork\norigin\n");
	}

	#[test]
	fn nothing_is_left_of_one_that_does_not_come() {
		let here = tempfile::tempdir().unwrap();
		let (_project, mut listing) = theirs(here.path());
		let folder = here.path().join("others");
		for branch in ["--upload-pack=touch x", "other", "a b"] {
			listing.default_branch = branch.into();
			assert!(
				bring(&folder, &listing, &Stop::default()).is_err(),
				"{branch}"
			);
		}
		assert!(!place(&folder, &listing.slug).exists());
		assert!(!folder.join(".half").exists());
	}

	#[test]
	fn one_that_grows_when_it_is_written_is_not() {
		let project = Folder::repository();
		for name in ["a", "b", "c"] {
			project.write(name, "0123456789");
		}
		project.commit("one");
		let git = Git::new(project.path());
		weigh(&git, "HEAD", 3, 30).unwrap();
		assert!(weigh(&git, "HEAD", 2, 30).is_err());
		assert!(weigh(&git, "HEAD", 3, 29).is_err());
	}
}
