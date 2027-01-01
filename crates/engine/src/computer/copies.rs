use std::{
	collections::HashSet,
	fs,
	os::unix::fs::MetadataExt,
	path::{Path, PathBuf},
};

use super::{ComputerFailure, Copies};
use crate::{GitError, Repository, Update, WorkCopy, engine::State};

/// A project and the branches its tasks are in.
struct Kept {
	project: PathBuf,
	branches: HashSet<String>,
}

impl State {
	/// Where the copies of every project are, next to the database.
	pub(crate) fn copies_folder(&self) -> Option<PathBuf> {
		Some(self.store.as_ref()?.folder()?.join("copies"))
	}

	pub(crate) fn measure_copies(&mut self) {
		let Some(folder) = self.copies_folder() else {
			return;
		};
		let kept = self.kept();
		self.work(
			"copies",
			move || measure(&folder, &kept),
			|state, copies| state.change_computer(|computer| computer.copies = copies),
		);
	}

	/// Deletes the copies of the tasks that are not in the list, but those with work that is nowhere
	/// else.
	pub(crate) fn delete_closed_copies(&mut self) {
		let Some(folder) = self.copies_folder() else {
			self.change_computer(|computer| {
				if let Some(copies) = &mut computer.copies {
					copies.closed = 0;
				}
			});
			return;
		};
		let kept = self.kept();
		self.change_computer(|computer| {
			if let Some(copies) = &mut computer.copies {
				copies.deleting = true;
			}
		});
		self.work(
			"copies",
			move || {
				let left = delete(&folder, &kept);
				(measure(&folder, &kept), left)
			},
			|state, (copies, left)| {
				state.change_computer(|computer| computer.copies = copies);
				if left > 0 {
					let failure = ComputerFailure::CopiesKept { count: left };
					state.tell(Update::Failed(failure.into()));
				}
			},
		);
	}

	fn kept(&self) -> Vec<Kept> {
		let closing = self.closing_task();
		let projects = self.data.world.projects.iter();
		projects
			.filter(|project| project.git && !project.missing)
			.map(|project| Kept {
				project: project.path.clone(),
				branches: project
					.tasks
					.iter()
					.map(|task| &**task)
					// The one that was just closed can still come back.
					.chain(closing.filter(|task| task.project == project.id))
					.filter_map(|task| task.branch.clone())
					.collect(),
			})
			.collect()
	}
}

/// The copies of a project, and whether each is of a task in the list.
fn copies(folder: &Path, kept: &Kept) -> Option<(Repository, Vec<(WorkCopy, bool)>)> {
	let repository = Repository::open(&kept.project, folder).ok()?;
	let copies = repository.copies().ok()?;
	let copies = copies
		.into_iter()
		.map(|copy| {
			let open = kept.branches.contains(&copy.branch);
			(copy, open)
		})
		.collect();
	Some((repository, copies))
}

/// There is none while there are no copies.
fn measure(folder: &Path, kept: &[Kept]) -> Option<Copies> {
	let mut found = None;
	for project in kept {
		let (_, copies) = copies(folder, project).unzip();
		for (copy, open) in copies.into_iter().flatten() {
			let found = found.get_or_insert_with(Copies::default);
			let size = size(&copy.root);
			if open {
				found.open += size;
			} else {
				found.closed += size;
			}
		}
	}
	found
}

/// Says how many could not be deleted.
fn delete(folder: &Path, kept: &[Kept]) -> usize {
	let mut left = 0;
	for project in kept {
		let Some((repository, copies)) = copies(folder, project) else {
			continue;
		};
		for (copy, _) in copies.iter().filter(|(_, open)| !open) {
			match repository.remove(copy, false) {
				Ok(()) | Err(GitError::Gone) => {}
				Err(_) => left += 1,
			}
		}
	}
	left
}

/// What a folder takes in the disk. A file with two names counts once, and links are not followed.
fn size(folder: &Path) -> u64 {
	let mut seen = HashSet::new();
	let mut total = 0;
	let mut folders = vec![folder.to_owned()];
	while let Some(folder) = folders.pop() {
		let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
		for entry in entries {
			let Ok(data) = entry.metadata() else {
				continue;
			};
			if data.is_dir() {
				folders.push(entry.path());
			} else if data.nlink() < 2 || seen.insert((data.dev(), data.ino())) {
				total += data.blocks() * 512;
			}
		}
	}
	total
}

#[cfg(test)]
mod tests {
	use std::process::Command;

	use super::*;
	use crate::Start;

	fn git(folder: &Path, arguments: &[&str]) {
		let done = Command::new("git")
			.current_dir(folder)
			.env("GIT_CONFIG_GLOBAL", "/dev/null")
			.env("GIT_CONFIG_NOSYSTEM", "1")
			.args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
			.args(arguments)
			.output()
			.unwrap();
		assert!(done.status.success(), "{done:?}");
	}

	#[test]
	fn deletes_the_copies_of_closed_tasks_and_keeps_work_that_is_only_there() {
		let place = tempfile::tempdir().unwrap();
		let (project, folder) = (place.path().join("recetario"), place.path().join("copies"));
		fs::create_dir(&project).unwrap();
		git(&project, &["init", "-q", "-b", "main"]);
		fs::write(project.join("one.txt"), "one\n").unwrap();
		git(&project, &["add", "."]);
		git(&project, &["commit", "-q", "-m", "one"]);

		let repository = Repository::open(&project, &folder).unwrap();
		let [open, closed, unsaved] = ["open", "closed", "unsaved"]
			.map(|title| repository.create(title, Start::CheckedOut).unwrap());
		fs::write(unsaved.root.join("two.txt"), "only here\n").unwrap();
		let kept = [Kept {
			project,
			branches: HashSet::from([open.branch.clone()]),
		}];

		let before = measure(&folder, &kept).unwrap();
		assert!(before.open > 0 && before.closed > before.open);
		assert_eq!(delete(&folder, &kept), 1);
		assert!(open.root.exists() && unsaved.root.exists() && !closed.root.exists());
		assert!(measure(&folder, &kept).unwrap().closed < before.closed);
	}

	#[test]
	fn without_copies_there_is_nothing_to_say() {
		let place = tempfile::tempdir().unwrap();
		let kept = [Kept {
			project: place.path().into(),
			branches: HashSet::new(),
		}];
		assert_eq!(measure(&place.path().join("copies"), &kept), None);
	}
}
